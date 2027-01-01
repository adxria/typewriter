//! User settings and where the app keeps its files.

use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, ser::to_document, value};

use crate::{
    ocr::Language,
    platform::{self, Folders},
    shortcut::{self, Shortcut},
};

const DEFAULT_CONFIG: &str = r#"# typewriter settings. It is easier to change them on the page. After changing
# them here, restart typewriter.

# Freezes the screen so you can drag a box over the text you want. Combine Ctrl,
# Alt, Shift and Win with a key such as Q, F8, `, PageUp, Numpad5, MouseMiddle,
# Mouse4 or Mouse5. The page can record any other key. "none" turns it off.
shortcut = "Alt+Q"

# "ja" fixes typical mistakes in Japanese text and leaves out furigana.
# "other" keeps the text exactly as it was recognized.
language = "ja"

# Where the text goes: "page", "clipboard" or "both". The menu of the icon near
# the clock changes this too. Only text that goes to the page is saved.
output = "both"

# Saves a picture of the game with each text that you grab for the page, and with
# subtitles if the game mod supports it. false turns this off.
pictures = true

# Saves the sound of spoken lines if the game mod supports it. false turns this
# off.
sound = true

# The category for text that you grab, for example the name of a game. "" leaves
# it without one.
category = ""

# The page is at http://127.0.0.1:7373. Change the number if another program
# already uses it.
port = 7373

# The links next to each text. {text} is replaced with the text.
[[links]]
name = "Translate"
url = "https://translate.google.com/?sl=auto&op=translate&text={text}"

[[links]]
name = "ChatGPT"
url = "https://chatgpt.com/?q=I am learning a language with games. Translate this text and explain its words and grammar: {text}"

[[links]]
name = "Claude"
url = "https://claude.ai/new?q=I am learning a language with games. Translate this text and explain its words and grammar: {text}"
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_shortcut", with = "shortcut::or_none")]
    pub shortcut: Option<Shortcut>,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub output: Output,
    #[serde(default = "turned_on")]
    pub pictures: bool,
    #[serde(default = "turned_on")]
    pub sound: bool,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_links")]
    pub links: Vec<Link>,
}

/// Where grabbed text goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    Page,
    Clipboard,
    #[default]
    Both,
}

/// A website that opens with the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub name: String,
    pub url: String,
}

fn default_shortcut() -> Option<Shortcut> {
    Some(Shortcut {
        alt: true,
        ctrl: false,
        shift: false,
        win: false,
        key: b'Q'.into(),
    })
}

fn turned_on() -> bool {
    true
}

fn default_port() -> u16 {
    7373
}

fn default_links() -> Vec<Link> {
    #[derive(Deserialize)]
    struct Links {
        links: Vec<Link>,
    }
    let defaults: Links =
        toml_edit::de::from_str(DEFAULT_CONFIG).expect("the built-in settings are valid");
    defaults.links
}

impl Output {
    pub fn to_page(self) -> bool {
        self != Self::Clipboard
    }

    pub fn to_clipboard(self) -> bool {
        self != Self::Page
    }
}

/// The app's files live in a `data` folder next to the program if there is
/// one, which makes it portable, and in the user's profile otherwise.
pub struct Paths {
    pub config: PathBuf,
    pub history: PathBuf,
    pub screen_ai: PathBuf,
}

impl Paths {
    pub fn find() -> Result<Self> {
        let portable = env::current_exe()?.with_file_name("data");
        let Folders { config, data } = if portable.is_dir() {
            Folders {
                config: portable.clone(),
                data: portable,
            }
        } else {
            platform::folders()?
        };
        for folder in [&config, &data] {
            fs::create_dir_all(folder)
                .with_context(|| format!("could not create {}", folder.display()))?;
        }
        Ok(Self {
            config: config.join("config.toml"),
            history: data.join("history.jsonl"),
            screen_ai: data.join("screen-ai"),
        })
    }
}

impl Config {
    /// Reads the settings, creating the file with defaults the first time.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::write(path, DEFAULT_CONFIG).map(|()| DEFAULT_CONFIG.to_owned())
            }
            result => result,
        }
        .with_context(|| format!("could not open {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("there is a mistake in {}", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        let config: Self = toml_edit::de::from_str(without_mark(text))?;
        config.check()?;
        Ok(config)
    }

    /// Finds mistakes that the types allow.
    pub fn check(&self) -> Result<()> {
        // Browsers treat port 80 differently, and port 0 is a random one.
        ensure!(self.port >= 1024, "the port must be 1024 or higher");
        check_links(&self.links)
    }
}

fn check_links(links: &[Link]) -> Result<()> {
    for Link { name, url } in links {
        ensure!(!name.trim().is_empty(), "a link has no name");
        ensure!(
            url.starts_with("https://") || url.starts_with("http://"),
            "the address of the link \"{name}\" must start with https://"
        );
    }
    Ok(())
}

/// Changes some settings and leaves everything else in the file as it is.
pub fn update(path: &Path, change: impl FnOnce(&mut Config)) -> Result<()> {
    // The page and the menu can both change settings.
    static LOCK: Mutex<()> = Mutex::new(());
    let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let text =
        fs::read_to_string(path).with_context(|| format!("could not open {}", path.display()))?;
    let mistake = || format!("there is a mistake in {}", path.display());
    let old = Config::parse(&text).with_context(mistake)?;
    let mut document: DocumentMut = without_mark(&text).parse().with_context(mistake)?;
    let mut new = old.clone();
    change(&mut new);
    new.check()?;

    let old = to_document(&old)?;
    for (key, item) in to_document(&new)?.iter() {
        if item.to_string() != old[key].to_string() {
            let item = match key {
                "links" => link_tables(&new.links),
                _ => item.clone(),
            };
            replace(&mut document, key, item);
        }
    }
    fs::write(path, document.to_string())
        .with_context(|| format!("could not write {}", path.display()))
}

fn link_tables(links: &[Link]) -> Item {
    if links.is_empty() {
        return value(Array::new());
    }
    let mut tables = ArrayOfTables::new();
    for link in links {
        let mut table = Table::new();
        table["name"] = value(&link.name);
        table["url"] = value(&link.url);
        tables.push(table);
    }
    Item::ArrayOfTables(tables)
}

/// Keeps the comments around the old value.
fn replace(document: &mut DocumentMut, key: &str, mut item: Item) {
    if let Some(old) = document.get(key) {
        if let (Some(old), Some(new)) = (old.as_value(), item.as_value_mut()) {
            *new.decor_mut() = old.decor().clone();
        }
        // The comment above a list of tables belongs to its first table.
        if let Some(old) = first_table(old)
            && let Some(new) = item
                .as_array_of_tables_mut()
                .and_then(|tables| tables.get_mut(0))
        {
            *new.decor_mut() = old.decor().clone();
        }
    }
    document[key] = item;
}

fn first_table(item: &Item) -> Option<&Table> {
    item.as_array_of_tables()?.get(0)
}

/// Notepad can add a byte order mark, which TOML does not allow.
fn without_mark(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    #[test]
    fn default_file_matches_the_built_in_defaults() {
        let written = Config::parse(DEFAULT_CONFIG).unwrap();
        let built_in = Config::parse("").unwrap();
        assert_eq!(written, built_in);
    }

    #[test]
    fn reports_mistakes() {
        assert!(Config::parse("shortcut = \"Alt\"").is_err());
        assert!(Config::parse("shortcut = \"\"").is_err());
        assert!(Config::parse("shortcutt = \"Alt+Q\"").is_err());
        assert!(Config::parse("output = \"printer\"").is_err());
        assert!(Config::parse("port = 80").is_err());
        assert!(Config::parse("[[links]]\nname = \"a\"\nurl = \"javascript:b\"").is_err());
        assert!(Config::parse("\u{feff}language = \"other\"").is_ok());
    }

    #[test]
    fn changes_keep_the_rest_of_the_file() {
        let folder = TestFolder::new();
        let path = folder.path.join("config.toml");
        let old = "\u{feff}# my notes\r\nshortcut = \"F9\" # easy\r\n";
        fs::write(&path, old).unwrap();
        let link = Link {
            name: "辞書".to_owned(),
            url: "https://example.com/?q=\"{text}\"".to_owned(),
        };

        update(&path, |config| config.links = vec![link.clone()]).unwrap();
        update(&path, |config| config.output = Output::Page).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# my notes") && text.contains("# easy"));
        assert!(!text.contains("port") && !text.contains("language"));
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.shortcut, "F9".parse().ok());
        assert_eq!(config.output, Output::Page);
        assert_eq!(config.links, [link]);

        let new = Config {
            shortcut: None,
            language: Language::Other,
            output: Output::Both,
            pictures: false,
            sound: false,
            category: "RESIDENT \"EVIL\" 3".to_owned(),
            port: 8000,
            links: Vec::new(),
        };
        update(&path, |config| *config = new.clone()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# my notes") && text.contains("# easy"));
        assert_eq!(Config::parse(&text).unwrap(), new);

        assert!(update(&path, |config| config.port = 80).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn default_file_can_be_changed() {
        let folder = TestFolder::new();
        let path = folder.path.join("config.toml");
        fs::write(&path, DEFAULT_CONFIG).unwrap();
        update(&path, |config| {
            config.links.remove(0);
            config.output = Output::Clipboard;
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.output, Output::Clipboard);
        assert_eq!(config.links, default_links()[1..]);
        assert!(text.contains("# The links next to each text."));
    }
}
