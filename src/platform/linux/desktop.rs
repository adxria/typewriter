//! The icon in the tray, notifications and other programs.

use std::{
    cell::Cell, collections::HashMap, path::Path, process::Command as Process, rc::Rc,
    sync::mpsc::Sender, thread,
};

use anyhow::{Context, Result, ensure};
use ksni::{
    Icon, Tray,
    blocking::{Handle, TrayMethods},
    menu::{MenuItem, RadioGroup, RadioItem, StandardItem},
};
use zbus::{Connection, Variant};

use super::{
    grabber::ScreenGrabber,
    inbox::{Inbox, Message},
};
use crate::{
    app::{Command, Event},
    config::{Config, Output},
    platform::{Desktop, Grabber},
};

/// What the menu offers.
const OUTPUTS: [(Output, &str); 3] = [
    (Output::Both, "Send text to page and clipboard"),
    (Output::Page, "Send text to page only"),
    (Output::Clipboard, "Send text to clipboard only"),
];

const ICON: &[u8] = include_bytes!("../../../assets/icon.png");

pub struct Shell {
    /// Nothing if the desktop has no place for icons.
    tray: Option<Handle<Item>>,
    /// What the menu shows as chosen.
    output: Cell<Output>,
    inbox: Rc<Inbox>,
    /// Nothing if the desktop does not support it.
    grabber: Option<ScreenGrabber>,
}

struct Item {
    icon: Vec<Icon>,
    /// Where grabbed text goes. Nothing if the user cannot grab text.
    output: Option<Output>,
    tell: Box<dyn Fn(Command) + Send>,
}

impl Shell {
    pub fn new(inbox: Rc<Inbox>, messages: Sender<Message>, config: &Config) -> Self {
        let tell = {
            let messages = messages.clone();
            // This only fails when the app is about to end.
            move |command| drop(messages.send(Message::App(Event::Command(command))))
        };
        let grabber = ScreenGrabber::new(inbox.clone(), messages, config.shortcut.clone());
        let item = Item {
            output: grabber.is_some().then_some(config.output),
            icon: icon().into_iter().collect(),
            tell: Box::new(tell),
        };
        // The app may start before the panel with the icons.
        let tray = item.assume_sni_available(true).spawn();
        if let Err(error) = &tray {
            eprintln!("typewriter: there is no icon: {error}");
        }
        Self {
            tray: tray.ok(),
            output: Cell::new(config.output),
            inbox,
            grabber,
        }
    }

    /// The page can change this too.
    pub fn show_output(&self, output: Output) {
        if self.output.replace(output) != output
            && let Some(tray) = &self.tray
        {
            tray.update(|item| item.output = item.output.map(|_| output));
        }
    }
}

impl Desktop for Shell {
    fn notify(&self, title: &str, text: &str) {
        let (title, text) = (title.to_owned(), text.to_owned());
        // The desktop can take a while to answer.
        thread::spawn(move || notify(&title, &text));
    }

    fn open(&self, address: &str) -> Result<()> {
        open(address)
    }

    fn edit(&self, file: &Path) -> Result<()> {
        open(file.to_str().context("the path is not valid text")?)
    }

    fn quit(&self) {
        self.inbox.quit();
        if let Some(tray) = &self.tray {
            tray.shutdown().wait();
        }
    }

    fn grabber(&self) -> Option<&dyn Grabber> {
        self.grabber.as_ref().map(|grabber| grabber as &dyn Grabber)
    }
}

impl Tray for Item {
    fn id(&self) -> String {
        "typewriter".to_owned()
    }

    fn title(&self) -> String {
        "typewriter".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icon.clone()
    }

    fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
        (self.tell)(Command::OpenPage);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, command| {
            StandardItem {
                label: label.to_owned(),
                activate: Box::new(move |item: &mut Self, _| (item.tell)(command)),
                ..StandardItem::default()
            }
            .into()
        };
        let mut menu = vec![item("Open page", Command::OpenPage), MenuItem::Separator];
        if let Some(output) = self.output {
            let outputs = RadioGroup {
                selected: (OUTPUTS.iter())
                    .position(|(known, _)| *known == output)
                    .unwrap_or_default(),
                select: Box::new(|item: &mut Self, index, _| {
                    (item.tell)(Command::Output(OUTPUTS[index].0));
                }),
                options: OUTPUTS
                    .map(|(_, label)| RadioItem {
                        label: label.to_owned(),
                        ..RadioItem::default()
                    })
                    .into(),
            };
            menu.extend([outputs.into(), MenuItem::Separator]);
        }
        menu.extend([
            item("Settings", Command::Settings),
            item("Quit", Command::Quit),
        ]);
        menu
    }
}

/// The tray wants the transparency of each pixel first.
fn icon() -> Option<Icon> {
    let mut picture = image::load_from_memory(ICON).ok()?.into_rgba8();
    for pixel in picture.pixels_mut() {
        pixel.0.rotate_right(1);
    }
    Some(Icon {
        width: picture.width().try_into().ok()?,
        height: picture.height().try_into().ok()?,
        data: picture.into_raw(),
    })
}

/// Opens an address or a file with the program that the user has chosen for it.
pub fn open(target: &str) -> Result<()> {
    let mut opener = Process::new("xdg-open")
        .arg(target)
        .spawn()
        .context("could not start xdg-open")?;
    // Some browsers only return when they are closed.
    let text = format!("Open {target} yourself.");
    thread::spawn(move || {
        let result = opener.wait();
        if !result.is_ok_and(|status| status.success()) {
            notify("No program could open this", &text);
        }
    });
    Ok(())
}

/// Also prints the text, because not every desktop shows notifications.
pub fn notify(title: &str, text: &str) {
    eprintln!("typewriter: {title}: {text}");
    if let Err(error) = send(title, text) {
        eprintln!("typewriter: could not show a notification: {error:#}");
    }
}

fn send(title: &str, text: &str) -> Result<()> {
    // Some desktops would read this as a mark for formatting.
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let answer = zruntime::block_on(async {
        let nothing: [&str; 0] = [];
        let hints: HashMap<&str, Variant> = HashMap::new();
        Connection::session()
            .await?
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(
                    "typewriter",
                    0u32,
                    "typewriter",
                    title,
                    text.as_str(),
                    &nothing[..],
                    hints,
                    -1i32,
                ),
            )
            .await
    })?;
    let id: u32 = answer.body().deserialize()?;
    ensure!(id != 0, "the desktop has not accepted it");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_can_be_shown() {
        let Icon {
            width,
            height,
            data,
        } = icon().unwrap();
        assert_eq!(data.len(), (width * height * 4) as usize);
        // Something is visible, and the corner is not.
        assert!(data.as_chunks::<4>().0.iter().any(|pixel| pixel[0] == 255));
    }
}
