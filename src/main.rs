#![cfg_attr(windows, windows_subsystem = "windows")]

use std::env;

use anyhow::anyhow;
use typewriter::{command, platform};

fn main() {
    let result = match env::args().nth(1).as_deref() {
        None => platform::run(),
        Some("grab") => command::grab(),
        Some(other) => Err(anyhow!(
            "\"{other}\" is not a command. There is only \"grab\"."
        )),
    };
    if let Err(error) = result {
        platform::show_error(&error);
    }
}
