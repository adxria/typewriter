//! The text that was sent to the page, kept in a file with one JSON object per
//! line.

use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: u64,
    /// Milliseconds since 1970.
    pub time: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The category. Mods send the name of the game, and the user can choose any
    /// name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
}

/// Text that is not in the history yet. Game mods send this as JSON.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLine {
    pub text: String,
    pub label: Option<String>,
    pub game: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    /// The user is waiting for this text, so the page always mentions it.
    Grab,
    Mod,
}

/// What the page is told about, as JSON.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Event<'a> {
    All {
        lines: &'a [Line],
    },
    Add {
        line: &'a Line,
        grabbed: bool,
    },
    /// These lines are different or were restored.
    Change {
        lines: &'a [Line],
    },
    Delete {
        ids: &'a [u64],
    },
}

pub struct History {
    path: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    lines: Vec<Line>,
    /// Deleted lines can be restored until the app is closed.
    deleted: Vec<Line>,
    next_id: u64,
    /// Saving a line has failed, so the file may end with half of it.
    has_partial_line: bool,
    listeners: Vec<Sender<Arc<str>>>,
}

impl History {
    pub fn open(path: PathBuf) -> Result<Self> {
        let lines = load(&path).with_context(|| format!("could not open {}", path.display()))?;
        let next_id = lines.iter().map(|line| line.id).max().unwrap_or(0) + 1;
        Ok(Self {
            path,
            state: Mutex::new(State {
                lines,
                next_id,
                ..State::default()
            }),
        })
    }

    pub fn add(&self, new: NewLine, source: Source) -> Result<Line> {
        let text = clean(&new.text);
        ensure!(!text.is_empty(), "there is no text");
        let mut state = self.lock();
        let line = Line {
            id: state.next_id,
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_millis() as u64),
            text,
            label: new.label.as_deref().and_then(clean_name),
            game: new.game.as_deref().and_then(clean_name),
        };
        if state.has_partial_line {
            let lines = state.lines.clone();
            self.save(&mut state, lines)?;
        }
        state.has_partial_line = true;
        append(&self.path, &line).context("could not save the text")?;
        state.has_partial_line = false;
        state.next_id += 1;
        state.publish(&Event::Add {
            line: &line,
            grabbed: source == Source::Grab,
        });
        state.lines.push(line.clone());
        Ok(line)
    }

    /// Returns whether the line exists.
    pub fn edit(&self, id: u64, text: &str) -> Result<bool> {
        let text = clean(text);
        ensure!(!text.is_empty(), "there is no text");
        let mut state = self.lock();
        let mut lines = state.lines.clone();
        let Some(line) = lines.iter_mut().find(|line| line.id == id) else {
            return Ok(false);
        };
        line.text = text;
        let line = line.clone();
        self.save(&mut state, lines)?;
        state.publish(&Event::Change { lines: &[line] });
        Ok(true)
    }

    /// Without a name, the lines have no category afterwards.
    pub fn move_to(&self, ids: &[u64], category: &str) -> Result<()> {
        let mut state = self.lock();
        let mut lines = state.lines.clone();
        let mut moved = Vec::new();
        for line in lines.iter_mut().filter(|line| ids.contains(&line.id)) {
            line.game = clean_name(category);
            moved.push(line.clone());
        }
        self.save(&mut state, lines)?;
        state.publish(&Event::Change { lines: &moved });
        Ok(())
    }

    pub fn delete(&self, ids: &[u64]) -> Result<()> {
        let mut state = self.lock();
        let (deleted, kept) = split(&state.lines, ids);
        self.save(&mut state, kept)?;
        state.deleted.extend(deleted);
        state.publish(&Event::Delete { ids });
        Ok(())
    }

    /// Brings back lines that were deleted since the app was started.
    pub fn restore(&self, ids: &[u64]) -> Result<()> {
        let mut state = self.lock();
        let (restored, still_deleted) = split(&state.deleted, ids);
        let mut lines = state.lines.clone();
        lines.extend(restored.iter().cloned());
        lines.sort_by_key(|line| line.id);
        self.save(&mut state, lines)?;
        state.deleted = still_deleted;
        state.publish(&Event::Change { lines: &restored });
        Ok(())
    }

    /// Receives all lines first and then every change.
    pub fn listen(&self) -> Receiver<Arc<str>> {
        let (sender, receiver) = mpsc::channel();
        let mut state = self.lock();
        let _ = sender.send(to_json(&Event::All {
            lines: &state.lines,
        }));
        state.listeners.push(sender);
        receiver
    }

    fn save(&self, state: &mut State, lines: Vec<Line>) -> Result<()> {
        rewrite(&self.path, &lines).context("could not save the history")?;
        state.lines = lines;
        state.has_partial_line = false;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn publish(&mut self, event: &Event) {
        let json = to_json(event);
        self.listeners
            .retain(|listener| listener.send(json.clone()).is_ok());
    }
}

fn to_json(event: &Event) -> Arc<str> {
    serde_json::to_string(event)
        .expect("events only contain text and numbers")
        .into()
}

/// Splits into the lines with one of these ids and all others.
fn split(lines: &[Line], ids: &[u64]) -> (Vec<Line>, Vec<Line>) {
    lines
        .iter()
        .cloned()
        .partition(|line| ids.contains(&line.id))
}

fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace(|c: char| c.is_control() && c != '\n' && c != '\t', "")
        .trim()
        .to_owned()
}

/// Labels and game names fit on one line.
fn clean_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = clean(&name);
    (!name.is_empty()).then_some(name)
}

fn load(path: &Path) -> Result<Vec<Line>> {
    let bytes = match fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let mut lines = Vec::new();
    let mut damaged = false;
    for json in bytes.split(|&byte| byte == b'\n') {
        if json.trim_ascii().is_empty() {
            continue;
        }
        match serde_json::from_slice(json) {
            Ok(line) => lines.push(line),
            Err(_) => damaged = true,
        }
    }
    // The computer may have crashed in the middle of a line. Keep what can be
    // read, and a copy of the rest in case it was something else.
    if damaged {
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        fs::copy(
            path,
            path.with_file_name(format!("history-damaged-{time}.jsonl")),
        )?;
    }
    if damaged || bytes.last().is_some_and(|&byte| byte != b'\n') {
        rewrite(path, &lines)?;
    }
    Ok(lines)
}

fn append(path: &Path, line: &Line) -> Result<()> {
    let mut json = serde_json::to_vec(line)?;
    json.push(b'\n');
    let mut file = File::options().append(true).create(true).open(path)?;
    Ok(file.write_all(&json)?)
}

/// Replaces the file in one step, so that a crash cannot leave half of it.
fn rewrite(path: &Path, lines: &[Line]) -> Result<()> {
    let mut json = Vec::new();
    for line in lines {
        serde_json::to_writer(&mut json, line)?;
        json.push(b'\n');
    }
    let new = path.with_extension("jsonl.new");
    let mut file = File::create(&new)?;
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    Ok(fs::rename(&new, path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    fn new(text: &str) -> NewLine {
        NewLine {
            text: text.to_owned(),
            ..NewLine::default()
        }
    }

    fn texts(history: &History) -> Vec<String> {
        let state = history.lock();
        state.lines.iter().map(|line| line.text.clone()).collect()
    }

    #[test]
    fn changes_survive_a_restart() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let history = History::open(path.clone()).unwrap();
        for text in ["古い鍵", "junk", "ハーブ\r\nを使う"] {
            history.add(new(text), Source::Grab).unwrap();
        }
        assert!(history.edit(1, "古い鍵を拾った。").unwrap());
        assert!(!history.edit(9, "missing").unwrap());
        history.delete(&[2, 3]).unwrap();
        assert_eq!(texts(&history), ["古い鍵を拾った。"]);
        history.restore(&[3]).unwrap();

        let history = History::open(path).unwrap();
        assert_eq!(texts(&history), ["古い鍵を拾った。", "ハーブ\nを使う"]);
        assert_eq!(history.add(new("next"), Source::Mod).unwrap().id, 4);
    }

    #[test]
    fn refuses_empty_text() {
        let folder = TestFolder::new();
        let history = History::open(folder.path.join("history.jsonl")).unwrap();
        history.add(new("text"), Source::Mod).unwrap();
        assert!(history.add(new(" \n\0"), Source::Mod).is_err());
        assert!(history.edit(1, "").is_err());
        assert_eq!(texts(&history), ["text"]);
    }

    #[test]
    fn cleans_labels() {
        let folder = TestFolder::new();
        let history = History::open(folder.path.join("history.jsonl")).unwrap();
        let line = NewLine {
            text: "text".to_owned(),
            label: Some(" cut\nscene ".to_owned()),
            game: Some("  ".to_owned()),
        };
        let line = history.add(line, Source::Mod).unwrap();
        assert_eq!(line.label.as_deref(), Some("cut scene"));
        assert_eq!(line.game, None);
    }

    #[test]
    fn moves_lines_to_another_category() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let history = History::open(path.clone()).unwrap();
        for text in ["one", "two", "three"] {
            history.add(new(text), Source::Grab).unwrap();
        }
        history.move_to(&[1, 3, 9], " RESIDENT  EVIL 3 ").unwrap();
        history.move_to(&[3], "").unwrap();

        let history = History::open(path).unwrap();
        let state = history.lock();
        let games: Vec<_> = state.lines.iter().map(|it| it.game.as_deref()).collect();
        assert_eq!(games, [Some("RESIDENT EVIL 3"), None, None]);
    }

    #[test]
    fn keeps_readable_lines_of_a_damaged_file() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let history = History::open(path.clone()).unwrap();
        history.add(new("one"), Source::Mod).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend(br#"{"id":2,"time":0,"te"#);
        fs::write(&path, &bytes).unwrap();

        let history = History::open(path.clone()).unwrap();
        history.add(new("two"), Source::Mod).unwrap();
        assert_eq!(texts(&History::open(path).unwrap()), ["one", "two"]);
        let copies = fs::read_dir(&folder.path)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_string_lossy().contains("damaged"))
            .collect::<Vec<_>>();
        assert_eq!(copies.len(), 1);
        assert_eq!(fs::read(&copies[0]).unwrap(), bytes);
    }

    #[test]
    fn repairs_the_file_after_a_failed_save() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let history = History::open(path.clone()).unwrap();
        history.add(new("one"), Source::Mod).unwrap();

        // Saving fails while there is no folder.
        let away = folder.path.with_extension("away");
        fs::rename(&folder.path, &away).unwrap();
        assert!(history.add(new("lost"), Source::Mod).is_err());
        fs::rename(&away, &folder.path).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend(br#"{"id":2,"time":0,"te"#);
        fs::write(&path, bytes).unwrap();

        history.add(new("two"), Source::Mod).unwrap();
        assert_eq!(texts(&History::open(path).unwrap()), ["one", "two"]);
        assert_eq!(fs::read_dir(&folder.path).unwrap().count(), 1);
    }

    #[test]
    fn listeners_get_everything_and_then_changes() {
        let folder = TestFolder::new();
        let history = History::open(folder.path.join("history.jsonl")).unwrap();
        history.add(new("before"), Source::Mod).unwrap();
        let events = history.listen();
        history.add(new("after"), Source::Grab).unwrap();
        let all = events.recv().unwrap();
        assert!(all.contains(r#""type":"all""#) && all.contains("before"));
        let added = events.recv().unwrap();
        assert!(added.contains(r#""type":"add""#) && added.contains(r#""grabbed":true"#));
    }
}
