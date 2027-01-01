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

use crate::{
    media::{Kind, Media, files},
    tabs::{self, AllTabs, Shape},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: u64,
    /// Milliseconds since 1970.
    pub time: u64,
    pub text: String,
    /// The id of the tab that the text belongs to. Text that the user has grabbed
    /// has none. Version 0.1 called this a label.
    #[serde(default, alias = "label", skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// The category. Mods send the name of the game, and the user can choose any
    /// name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// How many bytes its picture has. This is only for the page. The files of the
    /// pictures say it when the app starts.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub picture: Option<u64>,
    /// The same for its sound.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub sound: Option<u64>,
}

/// Text that is not in the history yet. Game mods send this as JSON.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLine {
    pub text: String,
    #[serde(alias = "label")]
    pub tab: Option<String>,
    pub game: Option<String>,
    /// The number of the program that shows the text, if it wants a picture.
    pub process: Option<u32>,
    /// Whether it wants the sound of that program too.
    #[serde(default)]
    pub sound: bool,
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
        tabs: &'a AllTabs,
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
    /// A mod has different tabs now.
    Tabs {
        tabs: &'a AllTabs,
    },
}

pub struct History {
    path: PathBuf,
    /// The file with the tabs, next to the history.
    tabs: PathBuf,
    media: Media,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    lines: Vec<Line>,
    /// Deleted lines can be restored until the app is closed.
    deleted: Vec<Line>,
    tabs: AllTabs,
    next_id: u64,
    /// Saving a line has failed, so the file may end with half of it.
    has_partial_line: bool,
    listeners: Vec<Sender<Arc<str>>>,
}

impl History {
    pub fn open(path: PathBuf) -> Result<Self> {
        let mut lines =
            load(&path).with_context(|| format!("could not open {}", path.display()))?;
        let next_id = lines.iter().map(|line| line.id).max().unwrap_or(0) + 1;
        let media = Media::open(path.with_file_name("media"));
        media.find(&mut lines);
        let tabs = path.with_file_name("tabs.json");
        Ok(Self {
            state: Mutex::new(State {
                lines,
                tabs: tabs::load(&tabs),
                next_id,
                ..State::default()
            }),
            path,
            tabs,
            media,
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
            tab: new.tab.as_deref().and_then(clean_name),
            game: new.game.as_deref().and_then(clean_name),
            picture: None,
            sound: None,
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

    /// Saves the picture or the sound of a line. Does nothing if the line was
    /// deleted in the meantime.
    pub fn add_file(&self, kind: Kind, line: &Line, content: &[u8]) -> Result<()> {
        let mut state = self.lock();
        let is_same = |other: &&mut Line| (other.id, other.time) == (line.id, line.time);
        let Some(line) = state.lines.iter_mut().find(is_same) else {
            return Ok(());
        };
        self.media
            .save(kind, line, content)
            .with_context(|| format!("could not save the {kind}"))?;
        *kind.size_in(line) = Some(content.len() as u64);
        let line = line.clone();
        state.publish(&Event::Change { lines: &[line] });
        Ok(())
    }

    /// Returns the picture or the sound of a line.
    pub fn file(&self, kind: Kind, id: u64) -> Option<Vec<u8>> {
        let line = {
            let state = self.lock();
            state.lines.iter().find(|line| line.id == id)?.clone()
        };
        self.media.read(kind, &line)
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

    /// Changes the category, the tab or both. With an empty name, the lines have
    /// none afterwards.
    pub fn move_to(&self, ids: &[u64], category: Option<&str>, tab: Option<&str>) -> Result<()> {
        let mut state = self.lock();
        let mut lines = state.lines.clone();
        let mut moved = Vec::new();
        for line in lines.iter_mut().filter(|line| ids.contains(&line.id)) {
            if let Some(category) = category {
                line.game = clean_name(category);
            }
            if let Some(tab) = tab {
                line.tab = clean_name(tab);
            }
            moved.push(line.clone());
        }
        self.save(&mut state, lines)?;
        state.publish(&Event::Change { lines: &moved });
        Ok(())
    }

    pub fn delete(&self, ids: &[u64]) -> Result<()> {
        let mut state = self.lock();
        let (deleted, kept) = split(&state.lines, ids);
        self.media.delete(Kind::ALL, &deleted)?;
        if let Err(error) = self.save(&mut state, kept) {
            self.media.restore(files(Kind::ALL, &deleted));
            return Err(error);
        }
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
        // Files that were deleted before their text stay deleted.
        self.media.restore(files(Kind::ALL, &restored));
        state.deleted = still_deleted;
        self.look_at_files(&mut state, ids);
        Ok(())
    }

    /// Deletes only the pictures or only the sound of these lines.
    pub fn delete_files(&self, kind: Kind, ids: &[u64]) -> Result<()> {
        let mut state = self.lock();
        let (lines, _) = split(&state.lines, ids);
        self.media.delete(&[kind], &lines)?;
        self.look_at_files(&mut state, ids);
        Ok(())
    }

    /// Brings back files that were deleted since the app was started.
    pub fn restore_files(&self, kind: Kind, ids: &[u64]) -> Result<()> {
        let mut state = self.lock();
        let (lines, _) = split(&state.lines, ids);
        self.media.restore(lines.iter().map(|line| (kind, line)));
        self.look_at_files(&mut state, ids);
        Ok(())
    }

    /// Tells the page about these lines and the files that they have now.
    fn look_at_files(&self, state: &mut State, ids: &[u64]) {
        self.media.find(&mut state.lines);
        let (lines, _) = split(&state.lines, ids);
        state.publish(&Event::Change { lines: &lines });
    }

    /// Uses the tabs that a mod has sent for its game.
    pub fn shape(&self, shape: Shape) -> Result<()> {
        let Shape { game, tabs } = shape.check()?;
        self.change_tabs(|all| {
            let new = all.get(&game).cloned().unwrap_or_default().replaced(tabs);
            all.insert(game, new);
        })
    }

    /// Forgets a game and its tabs, until its mod sends them again. Its texts
    /// stay.
    pub fn forget(&self, game: &str) -> Result<()> {
        self.change_tabs(|all| {
            all.remove(game);
        })
    }

    fn change_tabs(&self, change: impl FnOnce(&mut AllTabs)) -> Result<()> {
        let mut state = self.lock();
        let mut tabs = state.tabs.clone();
        change(&mut tabs);
        if tabs == state.tabs {
            return Ok(());
        }
        tabs::save(&self.tabs, &tabs).context("could not save the tabs")?;
        state.publish(&Event::Tabs { tabs: &tabs });
        state.tabs = tabs;
        Ok(())
    }

    /// Receives all lines first and then every change.
    pub fn listen(&self) -> Receiver<Arc<str>> {
        let (sender, receiver) = mpsc::channel();
        let mut state = self.lock();
        let _ = sender.send(to_json(&Event::All {
            lines: &state.lines,
            tabs: &state.tabs,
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

/// The names of games and tabs fit on one line.
pub fn clean_name(name: &str) -> Option<String> {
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

fn rewrite(path: &Path, lines: &[Line]) -> Result<()> {
    let mut json = Vec::new();
    for line in lines {
        let line = Line {
            picture: None,
            sound: None,
            ..line.clone()
        };
        serde_json::to_writer(&mut json, &line)?;
        json.push(b'\n');
    }
    replace(path, &json)
}

/// Replaces the file in one step, so that a crash cannot leave half of it.
pub fn replace(path: &Path, content: &[u8]) -> Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let mut file = File::create(&new)?;
    file.write_all(content)?;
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
    fn deletes_only_pictures() {
        let folder = TestFolder::new();
        let history = History::open(folder.path.join("history.jsonl")).unwrap();
        for text in ["one", "two", "three"] {
            let line = history.add(new(text), Source::Mod).unwrap();
            history.add_file(Kind::Picture, &line, b"jpeg").unwrap();
        }
        let pictures = || {
            let state = history.lock();
            let pictures = state.lines.iter().map(|line| line.picture);
            pictures.collect::<Vec<_>>()
        };

        history.delete_files(Kind::Picture, &[1, 2]).unwrap();
        assert_eq!(pictures(), [None, None, Some(4)]);
        assert_eq!(history.file(Kind::Picture, 1), None);
        history.restore_files(Kind::Picture, &[1]).unwrap();
        assert_eq!(pictures(), [Some(4), None, Some(4)]);

        // Bringing back a text does not bring back what was deleted before it.
        history.delete(&[1, 2]).unwrap();
        history.restore(&[1, 2]).unwrap();
        assert_eq!(pictures(), [Some(4), None, Some(4)]);
    }

    #[test]
    fn keeps_sound_apart_from_pictures() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let history = History::open(path.clone()).unwrap();
        let line = history.add(new("one"), Source::Mod).unwrap();
        history.add_file(Kind::Picture, &line, b"jpeg").unwrap();
        history.add_file(Kind::Sound, &line, b"sound").unwrap();
        let files = |history: &History| {
            let line = &history.lock().lines[0];
            (line.picture, line.sound)
        };

        history.delete_files(Kind::Sound, &[1]).unwrap();
        assert_eq!(files(&history), (Some(4), None));
        history.restore_files(Kind::Sound, &[1]).unwrap();
        history.delete(&[1]).unwrap();
        history.restore(&[1]).unwrap();
        assert_eq!(files(&history), (Some(4), Some(5)));
        history.edit(1, "two").unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("sound"));

        let history = History::open(path).unwrap();
        assert_eq!(files(&history), (Some(4), Some(5)));
        assert_eq!(history.file(Kind::Sound, 1).as_deref(), Some(&b"sound"[..]));
    }

    #[test]
    fn deletes_nothing_if_a_picture_is_stuck() {
        let folder = TestFolder::new();
        let history = History::open(folder.path.join("history.jsonl")).unwrap();
        for text in ["one", "two"] {
            let line = history.add(new(text), Source::Mod).unwrap();
            history.add_file(Kind::Picture, &line, b"jpeg").unwrap();
        }
        let second = Kind::Picture.name_of(&history.lock().lines[1]);
        let media = folder.path.join("media");
        // Nobody else can use the file while this is open.
        #[cfg(windows)]
        let stuck = {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = File::options();
            let file = options.read(true).share_mode(0).open(media.join(second));
            file.unwrap()
        };
        // Open files can be moved here, but a file cannot replace a folder.
        #[cfg(not(windows))]
        let stuck = media.join("deleted").join(second);
        #[cfg(not(windows))]
        fs::create_dir_all(&stuck).unwrap();
        assert!(history.delete(&[1, 2]).is_err());
        assert!(history.delete_files(Kind::Picture, &[1, 2]).is_err());
        assert_eq!(history.lock().lines.len(), 2);
        assert!(history.file(Kind::Picture, 1).is_some());

        #[cfg(windows)]
        drop(stuck);
        #[cfg(not(windows))]
        fs::remove_dir(stuck).unwrap();
        history.delete(&[1, 2]).unwrap();
        assert!(history.lock().lines.is_empty());
    }

    #[test]
    fn keeps_pictures_with_their_lines() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let media = folder.path.join("media");
        let history = History::open(path.clone()).unwrap();
        let lines: Vec<_> = ["one", "two", "three"]
            .map(|text| history.add(new(text), Source::Mod).unwrap())
            .into();
        for line in &lines[..2] {
            history.add_file(Kind::Picture, line, b"jpeg").unwrap();
        }
        let having = |history: &History| {
            let state = history.lock();
            let lines = state.lines.iter().filter(|line| line.picture.is_some());
            lines.map(|line| line.id).collect::<Vec<_>>()
        };
        let count = || {
            let files = fs::read_dir(&media).unwrap().flatten();
            files.filter(|file| file.path().is_file()).count()
        };
        assert_eq!(having(&history), [1, 2]);
        assert_eq!(
            history.file(Kind::Picture, 1).as_deref(),
            Some(&b"jpeg"[..])
        );
        assert_eq!(history.file(Kind::Picture, 3), None);
        assert_eq!(history.lock().lines[0].picture, Some(4));

        history.delete(&[1, 2]).unwrap();
        assert_eq!(count(), 0);
        history.restore(&[1]).unwrap();
        assert_eq!((having(&history), count()), (vec![1], 1));
        // The picture was not ready before its line was deleted.
        history.add_file(Kind::Picture, &lines[1], b"late").unwrap();
        assert_eq!(count(), 1);
        assert!(!fs::read_to_string(&path).unwrap().contains("picture"));

        let history = History::open(path).unwrap();
        assert_eq!(having(&history), [1]);
        assert_eq!(history.lock().lines[0].picture, Some(4));
        assert!(!media.join("deleted").exists());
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
    fn cleans_names() {
        let folder = TestFolder::new();
        let history = History::open(folder.path.join("history.jsonl")).unwrap();
        let line = NewLine {
            text: "text".to_owned(),
            tab: Some(" cut\nscene ".to_owned()),
            game: Some("  ".to_owned()),
            ..NewLine::default()
        };
        let line = history.add(line, Source::Mod).unwrap();
        assert_eq!(line.tab.as_deref(), Some("cut scene"));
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
        history
            .move_to(&[1, 3, 9], Some(" RESIDENT  EVIL 3 "), None)
            .unwrap();
        history.move_to(&[1, 2], None, Some("note")).unwrap();
        history.move_to(&[3], Some(""), None).unwrap();
        history.move_to(&[2], None, Some("")).unwrap();

        let history = History::open(path).unwrap();
        let state = history.lock();
        let games: Vec<_> = state.lines.iter().map(|it| it.game.as_deref()).collect();
        assert_eq!(games, [Some("RESIDENT EVIL 3"), None, None]);
        let tabs: Vec<_> = state.lines.iter().map(|it| it.tab.as_deref()).collect();
        assert_eq!(tabs, [Some("note"), None, None]);
    }

    #[test]
    fn reads_labels_as_tabs() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        fs::write(
            &path,
            "{\"id\":1,\"time\":0,\"text\":\"a\",\"label\":\"note\"}\n",
        )
        .unwrap();
        let history = History::open(path.clone()).unwrap();
        assert_eq!(history.lock().lines[0].tab.as_deref(), Some("note"));
        history.edit(1, "b").unwrap();
        assert!(
            fs::read_to_string(path)
                .unwrap()
                .contains(r#""tab":"note""#)
        );
    }

    #[test]
    fn keeps_the_tabs_of_mods() {
        let folder = TestFolder::new();
        let path = folder.path.join("history.jsonl");
        let history = History::open(path.clone()).unwrap();
        let events = history.listen();
        let shape = |id: &str| {
            let json = format!(r#"{{"game":"Game","tabs":[{{"id":"{id}","name":"Notes"}}]}}"#);
            serde_json::from_str::<Shape>(&json).unwrap()
        };
        for id in ["note", "note", "file"] {
            history.shape(shape(id)).unwrap();
        }
        assert!(events.recv().unwrap().contains(r#""tabs":{}"#));
        // The same tabs again are not worth mentioning.
        assert_eq!(events.try_iter().count(), 2);

        let history = History::open(path.clone()).unwrap();
        let tabs = history.lock().tabs["Game"].clone();
        assert_eq!((tabs.listed.len(), tabs.old.len()), (1, 1));
        assert_eq!(tabs.old[0].id, "note");
        history.forget("Game").unwrap();
        assert!(History::open(path).unwrap().lock().tabs.is_empty());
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
