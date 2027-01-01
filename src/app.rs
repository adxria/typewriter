//! What the app does when something happens.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use anyhow::{Context, Error, Result};

use crate::{
    config::{self, Config, Output, Paths},
    history::{History, NewLine, Source},
    photographer::{Photographer, Subject},
    platform::{Desktop, Grabber},
    reader::{Reader, Reading, Report},
    recorder::{News, Recorder},
    server::{self, Page},
};

pub enum Event {
    /// The page or a game mod wants something.
    Page(server::Event),
    /// The user has chosen this in the menu of the icon.
    Command(Command),
    /// The user has pressed the shortcut.
    Shortcut,
    /// The text of a grabbed picture was read.
    Read(Report),
    /// Something has failed in the background.
    Problem(Problem),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    OpenPage,
    Output(Output),
    Settings,
    Quit,
}

/// What does not work, and why.
type Problem = (&'static str, Error);

pub struct App {
    desktop: Rc<dyn Desktop>,
    paths: Paths,
    /// Only there if the user can grab text.
    reader: Option<Reader>,
    photographer: Photographer,
    recorder: Recorder,
    history: Arc<History>,
    config: RefCell<Config>,
    /// The page, or why there is none.
    page: Result<Arc<Page>>,
}

impl App {
    /// `tell` is called from any thread. Its events belong into [`Self::handle`].
    pub fn start(
        desktop: Rc<dyn Desktop>,
        paths: Paths,
        config: Config,
        tell: impl Fn(Event) + Clone + Send + Sync + 'static,
    ) -> Result<Self> {
        let history = Arc::new(History::open(paths.history.clone())?);
        let complain = |title| {
            let tell = tell.clone();
            move |error| tell(Event::Problem((title, error)))
        };
        let features = desktop.grabber().map(Grabber::features);
        let page = Page::start(
            history.clone(),
            paths.config.clone(),
            config.port,
            features.unwrap_or_default(),
            {
                let tell = tell.clone();
                move |event| tell(Event::Page(event))
            },
        )
        .with_context(|| {
            format!(
                "Another program may already use port {}. Choose a different one in the settings.",
                config.port
            )
        });
        let photographer =
            Photographer::start(history.clone(), complain("Could not take a picture"));
        let recorder = Recorder::start(
            history.clone(),
            complain("Could not record the sound of the game"),
        );
        let reader = desktop.grabber().map(|_| {
            let tell = tell.clone();
            Reader::start(paths.screen_ai.clone(), move |report| {
                tell(Event::Read(report));
            })
        });
        let app = Self {
            desktop,
            paths,
            reader,
            photographer,
            recorder,
            history,
            config: RefCell::new(config),
            page,
        };
        if let Err(error) = &app.page {
            app.complain("The page does not work", error);
        }
        Ok(app)
    }

    /// The current setting, which the menu shows.
    pub fn output(&self) -> Output {
        self.config.borrow().output
    }

    /// Can be called again while the user is selecting something.
    pub fn handle(&self, event: Event) {
        match event {
            Event::Page(event) => self.handle_page(event),
            Event::Command(command) => match command {
                Command::OpenPage => self.open_page(),
                Command::Output(output) => self.change_output(output),
                Command::Settings => self.open_settings(),
                Command::Quit => self.desktop.quit(),
            },
            Event::Shortcut => self.grab(),
            Event::Read(report) => self.deliver(report),
            Event::Problem((title, error)) => self.complain(title, &error),
        }
    }

    fn handle_page(&self, event: server::Event) {
        let grabber = self.desktop.grabber();
        match event {
            server::Event::Changed(config) => self.apply(config),
            // Without a grabber, this drops the sender, which cancels.
            server::Event::Record(answer) => {
                if let Some(grabber) = grabber {
                    grabber.record_shortcut(answer);
                }
            }
            server::Event::StopRecording => {
                if let Some(grabber) = grabber {
                    grabber.stop_recording();
                }
            }
            server::Event::Grab => self.grab(),
            server::Event::Picture(line, process, time) => {
                if self.config.borrow().pictures {
                    self.photographer
                        .take(line, Subject::Program(process, time));
                }
            }
            // Lines that have started before the sound was turned off still need
            // their end.
            server::Event::Sound(time, news) => {
                if self.config.borrow().sound || matches!(news, News::Changed(..)) {
                    self.recorder.tell(time, news);
                }
            }
        }
    }

    fn grab(&self) {
        let Some(grabber) = self.desktop.grabber() else {
            return;
        };
        // Pressing the shortcut again closes the frozen screen.
        if grabber.cancel() {
            return;
        }
        let with_scene = {
            let config = self.config.borrow();
            config.pictures && config.output.to_page()
        };
        match grabber.select(with_scene) {
            Ok(Some(grab)) => {
                let language = self.config.borrow().language;
                if let Some(reader) = &self.reader {
                    reader.read(grab, language);
                }
            }
            Ok(None) => {}
            Err(error) => self.complain("Could not freeze the screen", &error),
        }
    }

    fn deliver(&self, report: Report) {
        let Reading { text, scene } = match report {
            Ok(reading) => reading,
            Err(error) => return self.complain("Could not read the text", &error),
        };
        if text.is_empty() {
            self.desktop
                .notify("No text found", "Try a slightly larger box.");
            return;
        }
        let (output, category) = {
            let config = self.config.borrow();
            (config.output, config.category.clone())
        };
        if output.to_clipboard()
            && let Some(grabber) = self.desktop.grabber()
            && let Err(error) = grabber.copy(&text)
        {
            self.complain("Could not copy the text", &error);
        }
        if output.to_page() {
            let line = NewLine {
                text,
                game: Some(category),
                ..NewLine::default()
            };
            match self.history.add(line, Source::Grab) {
                Ok(line) => {
                    if let Some(scene) = scene {
                        self.photographer.take(line, Subject::Scene(scene));
                    }
                }
                Err(error) => self.complain("Could not send the text to the page", &error),
            }
        }
    }

    fn complain(&self, title: &str, error: &Error) {
        self.desktop.notify(title, &format!("{error:#}"));
    }

    /// The page has saved these settings already.
    fn apply(&self, config: Config) {
        if let Some(grabber) = self.desktop.grabber() {
            grabber.set_shortcut(config.shortcut.clone());
        }
        self.config.replace(config);
    }

    fn open_page(&self) {
        match &self.page {
            Ok(page) => self.open(&format!("http://{}", page.address())),
            Err(error) => self.complain("The page does not work", error),
        }
    }

    fn open_settings(&self) {
        if let Ok(page) = &self.page {
            return self.open(&format!("http://{}/#settings", page.address()));
        }
        // Without the page, its port can only be changed in the file.
        if let Err(error) = self.desktop.edit(&self.paths.config) {
            self.complain("Could not open the settings", &error);
        }
    }

    fn open(&self, address: &str) {
        if self.desktop.open(address).is_err() {
            self.desktop.notify(
                "Could not open the page",
                &format!("Open {address} instead."),
            );
        }
    }

    fn change_output(&self, output: Output) {
        self.config.borrow_mut().output = output;
        if let Err(error) = config::update(&self.paths.config, |config| config.output = output) {
            self.complain("Could not save this setting", &error);
        }
    }
}
