#![cfg_attr(windows, windows_subsystem = "windows")]

use typewriter::platform;

fn main() {
    if let Err(error) = platform::run() {
        platform::show_error(&error);
    }
}
