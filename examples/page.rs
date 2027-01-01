//! Serves only the page, for working on it while typewriter is running.
//!
//! cargo run --example page -- <folder-with-config-and-history> <port>

use std::{env, path::Path, sync::Arc, thread};

use anyhow::{Context, Result};
use typewriter::{history::History, platform::Features, server::Page};

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let folder = args.next().context("pass the folder first")?;
    let port = args.next().context("pass the port second")?.parse()?;

    let folder = Path::new(&folder);
    let history = Arc::new(History::open(folder.join("history.jsonl"))?);
    let features = Features {
        grab: true,
        shortcut: true,
        recording_takes_focus: false,
    };
    let page = Page::start(history, folder.join("config.toml"), port, features, |_| {})?;
    println!("http://{}", page.address());
    loop {
        thread::park();
    }
}
