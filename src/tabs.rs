//! The tabs that game mods want for their text, kept in a file.

use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::history::clean_name;

/// The page has these tabs for every game.
const OWN_NAMES: [&str; 2] = ["All", "OCR"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    /// What texts are marked with. It is only shown in the settings of the mod.
    pub id: String,
    pub name: String,
}

/// What a game mod says about its game, as JSON.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub game: String,
    /// In the order in which the page shows them.
    pub tabs: Vec<Tab>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tabs {
    /// What the mod has sent last.
    pub listed: Vec<Tab>,
    /// Tabs that the mod had before. Texts may still be in them.
    pub old: Vec<Tab>,
}

/// The tabs of each game.
pub type AllTabs = BTreeMap<String, Tabs>;

impl Shape {
    /// Cleans the names, or says what is wrong with them.
    pub fn check(self) -> Result<Self> {
        let game = clean_name(&self.game).unwrap_or_default();
        ensure!(!game.is_empty(), "the game has no name");
        let mut tabs: Vec<Tab> = Vec::new();
        for tab in self.tabs {
            let id = clean_name(&tab.id).unwrap_or_default();
            let name = clean_name(&tab.name).unwrap_or_default();
            ensure!(
                !id.is_empty() && !name.is_empty(),
                "every tab needs an id and a name"
            );
            ensure!(
                !OWN_NAMES.contains(&name.as_str()),
                "typewriter has a tab named {name} already"
            );
            for other in &tabs {
                ensure!(other.id != id, "two tabs have the id {id}");
                ensure!(other.name != name, "two tabs have the name {name}");
            }
            tabs.push(Tab { id, name });
        }
        Ok(Self { game, tabs })
    }
}

impl Tabs {
    /// The tabs after the mod has sent a new list.
    pub fn replaced(&self, listed: Vec<Tab>) -> Self {
        let mut old = self.listed.clone();
        old.extend(self.old.iter().cloned());
        old.retain(|tab| listed.iter().all(|new| new.id != tab.id));
        Self { listed, old }
    }
}

/// Every mod sends its tabs again when its game starts, so a missing or damaged
/// file is no problem.
pub fn load(path: &Path) -> AllTabs {
    fs::read(path)
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, tabs: &AllTabs) -> Result<()> {
    let new = path.with_extension("json.new");
    fs::write(&new, serde_json::to_vec_pretty(tabs)?)?;
    Ok(fs::rename(&new, path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, name: &str) -> Tab {
        Tab {
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    fn check(game: &str, tabs: &[Tab]) -> Result<Shape> {
        let shape = Shape {
            game: game.to_owned(),
            tabs: tabs.to_vec(),
        };
        shape.check()
    }

    #[test]
    fn refuses_unclear_tabs() {
        let shape = check(" A  Game ", &[tab(" note ", "Notes\nand files")]).unwrap();
        assert_eq!(shape.game, "A Game");
        assert_eq!(shape.tabs, [tab("note", "Notes and files")]);
        assert!(check("Game", &[]).is_ok());

        for (game, tabs) in [
            (" ", vec![tab("note", "Notes")]),
            ("Game", vec![tab("", "Notes")]),
            ("Game", vec![tab("note", " ")]),
            ("Game", vec![tab("note", "Notes"), tab("note", "Files")]),
            ("Game", vec![tab("note", "Notes"), tab("file", "Notes ")]),
            ("Game", vec![tab("all", "All")]),
            ("Game", vec![tab("screen", "OCR")]),
        ] {
            assert!(check(game, &tabs).is_err(), "{game} {tabs:?}");
        }
    }

    #[test]
    fn remembers_tabs_that_are_no_longer_listed() {
        let first = Tabs::default().replaced(vec![tab("note", "Notes"), tab("item", "Items")]);
        assert!(first.old.is_empty());
        // A new name is still the same tab.
        let second = first.replaced(vec![tab("item", "Inventory"), tab("file", "Files")]);
        assert_eq!(second.old, [tab("note", "Notes")]);
        let third = second.replaced(vec![tab("note", "Notes")]);
        assert_eq!(third.old, [tab("item", "Inventory"), tab("file", "Files")]);
        assert_eq!(third.replaced(third.listed.clone()), third);
    }
}
