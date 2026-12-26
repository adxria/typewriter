//! User settings and where the app keeps its files.

use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::{ocr::Language, shortcut::Shortcut};

const DEFAULT_CONFIG: &str = r#"# typewriter settings. Restart typewriter after changing them.

# Freezes the screen so you can drag a box over the text you want.
# Combine Ctrl, Alt, Shift and Win with a letter, a digit, F1 to F24, Space,
# Insert, Delete, Home, End, PageUp, PageDown, Pause or PrintScreen.
shortcut = "Alt+Q"

# "ja" fixes typical mistakes in Japanese text and leaves out furigana.
# "other" keeps the text exactly as it was recognized.
language = "ja"

# Where the text goes: "page", "clipboard" or "both". The menu of the icon near
# the clock changes this too. Only text that goes to the page is saved.
output = "both"

# The page is at http://127.0.0.1:7373. Change the number if another program
# already uses it.
port = 7373

# The links next to each text. The page can change them too. {text} is replaced
# with the text.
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_shortcut")]
    pub shortcut: Shortcut,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub output: Output,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_links")]
    pub links: Vec<Link>,
}

/// Where grabbed text goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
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

fn default_shortcut() -> Shortcut {
    Shortcut {
        alt: true,
        ctrl: false,
        shift: false,
        win: false,
        key: b'Q'.into(),
    }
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

    fn name(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Clipboard => "clipboard",
            Self::Both => "both",
        }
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
        let data = if portable.is_dir() {
            portable
        } else {
            PathBuf::from(env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?)
                .join("typewriter")
        };
        fs::create_dir_all(&data)
            .with_context(|| format!("could not create {}", data.display()))?;
        Ok(Self {
            config: data.join("config.toml"),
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
        // Browsers treat port 80 differently, and port 0 is a random one.
        ensure!(config.port >= 1024, "the port must be 1024 or higher");
        check_links(&config.links)?;
        Ok(config)
    }
}

pub fn save_output(path: &Path, output: Output) -> Result<()> {
    change(path, "output", value(output.name()))
}

pub fn save_links(path: &Path, links: &[Link]) -> Result<()> {
    check_links(links)?;
    let mut tables = ArrayOfTables::new();
    for link in links {
        let mut table = Table::new();
        table["name"] = value(&link.name);
        table["url"] = value(&link.url);
        tables.push(table);
    }
    let links = if links.is_empty() {
        value(toml_edit::Array::new())
    } else {
        Item::ArrayOfTables(tables)
    };
    change(path, "links", links)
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

/// Changes one setting and leaves everything else in the file as it is.
fn change(path: &Path, key: &str, item: Item) -> Result<()> {
    // The page and the menu can both change settings.
    static LOCK: Mutex<()> = Mutex::new(());
    let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let text =
        fs::read_to_string(path).with_context(|| format!("could not open {}", path.display()))?;
    let changed = with_change(&text, key, item)
        .with_context(|| format!("there is a mistake in {}", path.display()))?;
    fs::write(path, changed).with_context(|| format!("could not write {}", path.display()))
}

fn with_change(text: &str, key: &str, mut item: Item) -> Result<String> {
    let mut document: DocumentMut = without_mark(text).parse()?;
    // The comment above a list of tables belongs to its first table.
    if let Some(old) = document.get(key).and_then(first_table)
        && let Some(new) = item
            .as_array_of_tables_mut()
            .and_then(|tables| tables.get_mut(0))
    {
        *new.decor_mut() = old.decor().clone();
    }
    document[key] = item;
    let changed = document.to_string();
    Config::parse(&changed)?;
    Ok(changed)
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
        assert_eq!(written.shortcut, built_in.shortcut);
        assert_eq!(written.language, built_in.language);
        assert_eq!(written.output, built_in.output);
        assert_eq!(written.port, built_in.port);
        assert_eq!(written.links, built_in.links);
    }

    #[test]
    fn reports_mistakes() {
        assert!(Config::parse("shortcut = \"Q\"").is_err());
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

        save_links(&path, std::slice::from_ref(&link)).unwrap();
        save_output(&path, Output::Page).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# my notes") && text.contains("# easy"));
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.shortcut.to_string(), "F9");
        assert_eq!(config.output, Output::Page);
        assert_eq!(config.links, [link]);

        save_links(&path, &[]).unwrap();
        save_output(&path, Output::Both).unwrap();
        let config = Config::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(config.output, Output::Both);
        assert!(config.links.is_empty());
    }

    #[test]
    fn default_file_can_be_changed() {
        let folder = TestFolder::new();
        let path = folder.path.join("config.toml");
        fs::write(&path, DEFAULT_CONFIG).unwrap();
        save_links(&path, &default_links()[1..]).unwrap();
        save_output(&path, Output::Clipboard).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.output, Output::Clipboard);
        assert_eq!(config.links, default_links()[1..]);
        assert!(text.contains("# The links next to each text."));
    }
}
