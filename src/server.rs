//! The page in the browser, and the address where game mods send their text.
//!
//! Only programs on this computer can connect. Websites can try that too, from
//! the user's own browser, so requests that a different website has caused are
//! refused.

use std::{
    io::{Read, Write},
    mem,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Error, Result, anyhow};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tiny_http::{Method, Request, Server, StatusCode};

use crate::{
    config::{self, Config},
    history::{History, Line, NewLine, Source},
    media::Kind,
    platform::{self, Features},
    recorder::{Moment, News},
    shortcut::Shortcut,
    steam,
    tabs::Shape,
};

const MAX_BODY: u64 = 256 * 1024;

/// Writing something now and then is the only way to notice a closed page.
const HEARTBEAT: Duration = Duration::from_secs(15);

const RESTART_DELAY: Duration = Duration::from_millis(200);

/// How long the user has for pressing a new shortcut.
const RECORDING_TIME: Duration = Duration::from_secs(10);

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const SCRIPT: &str = "text/javascript; charset=utf-8";
const PNG: &str = "image/png";
const JPEG: &str = "image/jpeg";
const M4A: &str = "audio/mp4";
const JSON: &str = "application/json";
const TEXT: &str = "text/plain; charset=utf-8";

/// Part of every answer. Connections must not stay open after it: requests on
/// them would never be answered once the port has changed.
const HEADERS: &str = "Connection: close\r\n\
    Cache-Control: no-store\r\n\
    X-Content-Type-Options: nosniff\r\n\
    Content-Security-Policy: script-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'\r\n";

pub struct Page {
    history: Arc<History>,
    /// The file with the settings, which the page can change.
    config: PathBuf,
    features: Features,
    tell: Box<dyn Fn(Event) + Send + Sync>,
    /// Replaced when the port changes.
    server: Mutex<Arc<Server>>,
}

/// What the page or a game mod wants from the app.
pub enum Event {
    /// The user has saved new settings. They are in the file already.
    Changed(Config),
    /// Send the next shortcut that the user presses. Dropping the sender means
    /// that the user has cancelled.
    Record(Sender<Shortcut>),
    StopRecording,
    /// The user wants to grab text, or to stop if the screen is frozen already.
    Grab,
    /// The program with this number shows the text of a line since this time.
    Picture(Line, u32, Instant),
    /// Something has happened at this time to a line that a game speaks.
    Sound(Instant, News),
}

#[derive(Deserialize)]
struct NewText {
    text: String,
}

/// What is left out stays the same.
#[derive(Deserialize)]
struct Move {
    ids: Vec<u64>,
    game: Option<String>,
    tab: Option<String>,
}

struct Reply {
    status: u16,
    kind: &'static str,
    body: Vec<u8>,
}

fn listen(port: u16) -> Result<Arc<Server>> {
    let server = Server::http((Ipv4Addr::LOCALHOST, port)).map_err(|error| anyhow!("{error}"))?;
    Ok(Arc::new(server))
}

fn address_of(server: &Server) -> SocketAddr {
    let address = server.server_addr().to_ip();
    address.expect("the server listens on an IP address")
}

impl Page {
    /// Serves the page in the background. `tell` is called from any thread.
    pub fn start(
        history: Arc<History>,
        config: PathBuf,
        port: u16,
        features: Features,
        tell: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Self>> {
        let page = Arc::new(Self {
            history,
            config,
            features,
            tell: Box::new(tell),
            server: Mutex::new(listen(port)?),
        });
        let running = page.clone();
        thread::spawn(move || {
            loop {
                let server = running.server().clone();
                running.serve(&server);
                running.replace_stopped(&server);
            }
        });
        Ok(page)
    }

    pub fn address(&self) -> SocketAddr {
        address_of(&self.server())
    }

    fn server(&self) -> MutexGuard<'_, Arc<Server>> {
        self.server.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn serve(self: &Arc<Self>, server: &Server) {
        let port = address_of(server).port();
        for request in server.incoming_requests() {
            let page = self.clone();
            // A slow program must not keep the others waiting.
            thread::spawn(move || page.handle(request, port));
        }
    }

    /// The server gives up after a single failed connection. If it has stopped
    /// because the port was changed, the new one is already there.
    fn replace_stopped(&self, stopped: &Arc<Server>) {
        loop {
            {
                let mut current = self.server();
                if !Arc::ptr_eq(&current, stopped) {
                    return;
                }
                if let Ok(server) = listen(address_of(stopped).port()) {
                    *current = server;
                    return;
                }
            }
            thread::sleep(RESTART_DELAY);
        }
    }

    fn change_settings(&self, new: Config) -> Result<()> {
        new.check()?;
        let port = new.port;
        // Nothing is saved if the new port does not work.
        let server = if port == self.address().port() {
            None
        } else {
            let used = |_| anyhow!("another program may already use port {port}");
            Some(listen(port).map_err(used)?)
        };
        config::update(&self.config, |config| *config = new.clone())?;
        if let Some(server) = server {
            let old = mem::replace(&mut *self.server(), server);
            old.unblock();
        }
        (self.tell)(Event::Changed(new));
        Ok(())
    }

    /// Returns nothing if the user has cancelled or does not press anything.
    fn record_shortcut(&self) -> Option<Shortcut> {
        let (sender, answer) = mpsc::channel();
        (self.tell)(Event::Record(sender));
        let shortcut = answer.recv_timeout(RECORDING_TIME);
        if shortcut == Err(RecvTimeoutError::Timeout) {
            (self.tell)(Event::StopRecording);
        }
        shortcut.ok()
    }

    fn handle(&self, mut request: Request, port: u16) {
        let path = request.url().split('?').next().unwrap_or("").to_owned();
        let method = request.method().clone();
        let reply = if !is_trusted(&request, port, &path) {
            Reply::error(403, "requests from other websites are not allowed")
        } else if (&method, path.as_str()) == (&Method::Get, "/api/events") {
            // An error only means that the page was closed.
            let _ = self.send_events(request);
            return;
        } else {
            self.answer(&method, &path, &mut request)
                .unwrap_or_else(|error| error)
        };
        let _ = reply.send(request);
    }

    fn answer(&self, method: &Method, path: &str, request: &mut Request) -> Result<Reply, Reply> {
        let line = path.strip_prefix("/api/lines/");
        // Pictures and sound have the same addresses, except for the first word.
        let file = path
            .strip_prefix("/api/")
            .and_then(|path| path.split_once('/'))
            .and_then(|(kind, rest)| Some((Kind::named(kind)?, rest)));
        match (method, path) {
            (Method::Get, "/") => Ok(Reply::new(HTML, include_bytes!("../ui/dist/index.html"))),
            (Method::Get, "/page.css") => {
                Ok(Reply::new(CSS, include_bytes!("../ui/dist/page.css")))
            }
            (Method::Get, "/page.js") => {
                Ok(Reply::new(SCRIPT, include_bytes!("../ui/dist/page.js")))
            }
            (Method::Get, "/icon.png") => Ok(Reply::new(PNG, include_bytes!("../assets/icon.png"))),
            (Method::Get, "/api/cover") => {
                let game = request
                    .url()
                    .split_once("?game=")
                    .map_or("", |(_, game)| game);
                Ok(match steam::cover(&decode(game)) {
                    Some(cover) => Reply::new(JPEG, &cover),
                    None => Reply::done(),
                })
            }
            (Method::Get, _) if let Some((kind, id)) = file => self.file(kind, id),
            (Method::Get, "/api/settings") => Reply::json(200, &Config::load(&self.config)?),
            (Method::Get, "/api/features") => Reply::json(200, &self.features),
            (Method::Post, "/api/grab") => {
                if !self.features.grab {
                    return Err(Reply::error(501, "this desktop does not support it"));
                }
                (self.tell)(Event::Grab);
                Ok(Reply::done())
            }
            (Method::Post, "/api/shortcut") => match self.record_shortcut() {
                Some(shortcut) => Reply::json(200, &shortcut),
                None => Ok(Reply::done()),
            },
            (Method::Delete, "/api/shortcut") => {
                (self.tell)(Event::StopRecording);
                Ok(Reply::done())
            }
            (Method::Put, "/api/settings") => {
                // In two steps, so that a mistake in a setting is described
                // without its position in the JSON.
                let new: Value = read_json(request)?;
                let new: Config = serde_json::from_value(new).map_err(Error::from)?;
                self.change_settings(new)?;
                Ok(Reply::done())
            }
            (Method::Post, "/api/lines") => {
                let new: NewLine = read_json(request)?;
                let NewLine { process, sound, .. } = new;
                if sound && process.is_none() {
                    return Err(Reply::error(400, "sound needs the number of the process"));
                }
                let time = Instant::now();
                let line = self.history.add(new, Source::Mod)?;
                let reply = Reply::json(201, &line);
                // This needs the connection, so it cannot wait until after the
                // answer.
                let sender = request.remote_addr().copied();
                let port = self.address().port();
                if let Some(process) = process
                    && let Some(process) = platform::program_of(process, sender, port)
                {
                    if sound {
                        (self.tell)(Event::Sound(time, News::Started(line.clone(), process)));
                    }
                    (self.tell)(Event::Picture(line, process, time));
                }
                reply
            }
            (Method::Put, _)
                if let Some(id) = line.and_then(|line| line.strip_suffix("/sound"))
                    && let Ok(id) = id.parse() =>
            {
                let time = Instant::now();
                let moment: Moment = read_json(request)?;
                (self.tell)(Event::Sound(time, News::Changed(id, moment)));
                Ok(Reply::done())
            }
            (Method::Post, "/api/delete") => {
                let ids: Vec<u64> = read_json(request)?;
                self.history.delete(&ids)?;
                Ok(Reply::done())
            }
            (Method::Post, "/api/restore") => {
                let ids: Vec<u64> = read_json(request)?;
                self.history.restore(&ids)?;
                Ok(Reply::done())
            }
            (Method::Post, _) if let Some((kind, "delete")) = file => {
                let ids: Vec<u64> = read_json(request)?;
                self.history.delete_files(kind, &ids)?;
                Ok(Reply::done())
            }
            (Method::Post, _) if let Some((kind, "restore")) = file => {
                let ids: Vec<u64> = read_json(request)?;
                self.history.restore_files(kind, &ids)?;
                Ok(Reply::done())
            }
            (Method::Post, "/api/move") => {
                let Move { ids, game, tab } = read_json(request)?;
                self.history
                    .move_to(&ids, game.as_deref(), tab.as_deref())?;
                Ok(Reply::done())
            }
            (Method::Put, "/api/tabs") => {
                let shape: Shape = read_json(request)?;
                self.history.shape(shape)?;
                Ok(Reply::done())
            }
            (Method::Delete, "/api/tabs") => {
                let game: String = read_json(request)?;
                self.history.forget(&game)?;
                Ok(Reply::done())
            }
            (Method::Put, _) if let Some(id) = line.and_then(|id| id.parse().ok()) => {
                let new: NewText = read_json(request)?;
                if self.history.edit(id, &new.text)? {
                    Ok(Reply::done())
                } else {
                    Err(Reply::error(404, "this text was deleted"))
                }
            }
            _ => Err(Reply::error(404, "there is nothing here")),
        }
    }

    fn file(&self, kind: Kind, id: &str) -> Result<Reply, Reply> {
        let mime = match kind {
            Kind::Picture => JPEG,
            Kind::Sound => M4A,
        };
        let file = id.parse().ok().and_then(|id| self.history.file(kind, id));
        match file {
            Some(file) => Ok(Reply::new(mime, &file)),
            None => Err(Reply::error(404, &format!("there is no {kind}"))),
        }
    }

    /// Keeps the connection open and sends every change.
    fn send_events(&self, request: Request) -> std::io::Result<()> {
        let events = self.history.listen();
        let mut page = request.into_writer();
        write!(
            page,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{HEADERS}\r\nretry: 1000\n\n"
        )?;
        loop {
            match events.recv_timeout(HEARTBEAT) {
                Ok(event) => write!(page, "data: {event}\n\n")?,
                Err(RecvTimeoutError::Timeout) => page.write_all(b":\n\n")?,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            page.flush()?;
        }
    }
}

impl Reply {
    fn new(kind: &'static str, body: &[u8]) -> Self {
        Self {
            status: 200,
            kind,
            body: body.to_vec(),
        }
    }

    fn done() -> Self {
        Self {
            status: 204,
            ..Self::new(TEXT, b"")
        }
    }

    fn json(status: u16, value: &impl Serialize) -> Result<Self, Self> {
        let body = serde_json::to_vec(value).map_err(Error::from)?;
        Ok(Self {
            status,
            ..Self::new(JSON, &body)
        })
    }

    fn error(status: u16, text: &str) -> Self {
        Self {
            status,
            ..Self::new(TEXT, text.as_bytes())
        }
    }

    fn send(self, request: Request) -> std::io::Result<()> {
        let Self { status, kind, body } = self;
        let reason = StatusCode(status).default_reason_phrase();
        let length = body.len();
        let mut writer = request.into_writer();
        write!(
            writer,
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n{HEADERS}\r\n"
        )?;
        writer.write_all(&body)?;
        writer.flush()
    }
}

impl From<Error> for Reply {
    fn from(error: Error) -> Self {
        // Failing to use a file is the only problem that the sender did not
        // cause.
        let status = if error.root_cause().is::<std::io::Error>() {
            500
        } else {
            400
        };
        Self::error(status, &format!("{error:#}"))
    }
}

/// Browsers say which website has caused a request. Other programs do not send
/// these headers.
fn is_trusted(request: &Request, port: u16, path: &str) -> bool {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str())
    };
    // A website can point its own name to this computer.
    let Some(host) = header("Host") else {
        return false;
    };
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return false;
    }
    let same_origin = header("Origin").is_none_or(|origin| origin == format!("http://{host}"));
    // Opening the page from a link on another website is fine.
    let same_site = path == "/"
        || header("Sec-Fetch-Site").is_none_or(|site| matches!(site, "same-origin" | "none"));
    same_origin && same_site
}

/// Reverses `encodeURIComponent` in JavaScript.
fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [byte, after @ ..] = rest {
        let code = after.get(..2).and_then(|code| str::from_utf8(code).ok());
        let encoded = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        if let (b'%', Some(encoded)) = (byte, encoded) {
            bytes.push(encoded);
            rest = &after[2..];
        } else {
            bytes.push(*byte);
            rest = after;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn read_json<T: DeserializeOwned>(request: &mut Request) -> Result<T, Reply> {
    let mut body = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)
        .map_err(|error| Reply::error(400, &error.to_string()))?;
    if body.len() as u64 > MAX_BODY {
        return Err(Reply::error(413, "this is too long"));
    }
    serde_json::from_slice(&body).map_err(|error| Reply::error(400, &error.to_string()))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{BufRead, BufReader},
        net::{TcpListener, TcpStream},
        sync::mpsc::Receiver,
    };

    use super::*;
    use crate::{config::Link, ocr::Language, test_folder::TestFolder};

    const FEATURES: Features = Features {
        grab: true,
        shortcut: true,
        recording_takes_focus: false,
    };

    struct App {
        address: SocketAddr,
        folder: TestFolder,
        events: Receiver<Event>,
    }

    impl App {
        fn start() -> Self {
            Self::start_with(FEATURES)
        }

        fn start_with(features: Features) -> Self {
            let folder = TestFolder::new();
            let config = folder.path.join("config.toml");
            fs::write(&config, "").unwrap();
            let history = History::open(folder.path.join("history.jsonl")).unwrap();
            let (sender, events) = mpsc::channel();
            let page = Page::start(Arc::new(history), config, 0, features, move |event| {
                let _ = sender.send(event);
            });
            Self {
                address: page.unwrap().address(),
                folder,
                events,
            }
        }

        fn config(&self) -> Config {
            Config::load(&self.folder.path.join("config.toml")).unwrap()
        }

        fn change_settings(&self, config: &Config) -> (u16, String) {
            let body = serde_json::to_string(config).unwrap();
            self.send("PUT /api/settings", "", &body)
        }

        fn connect(&self, request: &str, headers: &str, body: &str) -> BufReader<TcpStream> {
            let mut stream = TcpStream::connect(self.address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let length = body.len();
            let headers = if headers.contains("Host:") {
                headers.to_owned()
            } else {
                format!("Host: {}\r\n{headers}", self.address)
            };
            write!(
                stream,
                "{request} HTTP/1.1\r\n{headers}Connection: close\r\nContent-Length: {length}\r\n\r\n{body}"
            )
            .unwrap();
            BufReader::new(stream)
        }

        /// Returns the status and everything after it.
        fn send(&self, request: &str, headers: &str, body: &str) -> (u16, String) {
            let mut answer = String::new();
            self.connect(request, headers, body)
                .read_to_string(&mut answer)
                .unwrap();
            (answer[9..12].parse().unwrap(), answer)
        }

        fn saved(&self) -> String {
            fs::read_to_string(self.folder.path.join("history.jsonl")).unwrap_or_default()
        }
    }

    const NEW: &str = r#"{"text":"鍵を拾った","tab":"cutscene"}"#;

    #[test]
    fn saves_text_from_mods() {
        let app = App::start();
        let (status, answer) = app.send("POST /api/lines", "", NEW);
        assert_eq!(status, 201);
        assert!(answer.contains(r#""id":1"#));
        assert!(app.saved().contains("鍵を拾った"));

        for (body, expected) in [
            ("", 400),
            ("{}", 400),
            (r#"{"text":" "}"#, 400),
            (r#"{"text":"a","tap":"b"}"#, 400),
            (r#"{"text":"a","tab":"b","label":"b"}"#, 400),
            (&format!(r#"{{"text":"{}"}}"#, "a".repeat(300_000)), 413),
        ] {
            assert_eq!(app.send("POST /api/lines", "", body).0, expected);
        }
        assert_eq!(app.saved().lines().count(), 1);
    }

    #[test]
    fn hands_out_pictures_and_sound() {
        for (kind, extension, mime) in [
            ("pictures", "jpg", "image/jpeg"),
            ("sounds", "m4a", "audio/mp4"),
        ] {
            let app = App::start();
            let get = format!("GET /api/{kind}/1");
            let delete = format!("POST /api/{kind}/delete");
            let restore = format!("POST /api/{kind}/restore");
            app.send("POST /api/lines", "", r#"{"text":"a"}"#);
            assert_eq!(app.send(&get, "", "").0, 404);
            let outside = format!("GET /api/{kind}/../config.toml");
            assert_eq!(app.send(&outside, "", "").0, 404);
            let line: Value = serde_json::from_str(&app.saved()).unwrap();
            let media = app.folder.path.join("media");
            fs::create_dir_all(&media).unwrap();
            let name = format!("1-{}.{extension}", line["time"]);
            fs::write(media.join(name), "content").unwrap();
            let (status, answer) = app.send(&format!("{get}?5"), "", "");
            assert_eq!(status, 200);
            assert!(answer.contains(mime) && answer.ends_with("content"));
            let other = "Sec-Fetch-Site: cross-site\r\n";
            assert_eq!(app.send(&get, other, "").0, 403);

            // The file was not there yet when the app started.
            app.send(&restore, "", "[1]");
            assert_eq!(app.send(&delete, other, "[1]").0, 403);
            assert_eq!(app.send(&delete, "", "[1]").0, 204);
            assert_eq!(app.send(&get, "", "").0, 404);
            assert_eq!(app.send(&restore, "", "[1]").0, 204);
            assert_eq!(app.send(&get, "", "").0, 200);
        }
    }

    #[test]
    fn passes_on_which_program_shows_a_text() {
        let app = App::start();
        app.send("POST /api/lines", "", r#"{"text":"a"}"#);
        assert!(app.events.try_recv().is_err());
        let (status, _) = app.send("POST /api/lines", "", r#"{"text":"b","process":42}"#);
        assert_eq!(status, 201);
        assert!(matches!(
            app.events.try_recv(),
            Ok(Event::Picture(line, 42, _)) if line.text == "b"
        ));
        assert_eq!(
            app.send("POST /api/lines", "", r#"{"text":"c","process":-1}"#)
                .0,
            400
        );
    }

    #[test]
    fn passes_on_what_happens_to_the_sound() {
        let app = App::start();
        let body = r#"{"text":"a","process":42,"sound":true}"#;
        assert_eq!(app.send("POST /api/lines", "", body).0, 201);
        assert!(matches!(
            app.events.try_recv(),
            Ok(Event::Sound(_, News::Started(line, 42))) if line.id == 1
        ));
        assert!(matches!(app.events.try_recv(), Ok(Event::Picture(..))));
        for (name, moment) in [
            ("paused", Moment::Paused),
            ("continued", Moment::Continued),
            ("ended", Moment::Ended),
        ] {
            let body = format!("\"{name}\"");
            assert_eq!(app.send("PUT /api/lines/1/sound", "", &body).0, 204);
            assert!(matches!(
                app.events.try_recv(),
                Ok(Event::Sound(_, News::Changed(1, it))) if it == moment
            ));
        }
        for (request, body, expected) in [
            ("PUT /api/lines/1/sound", "\"stopped\"", 400),
            ("PUT /api/lines/a/sound", "\"ended\"", 404),
            ("POST /api/lines", r#"{"text":"a","sound":true}"#, 400),
        ] {
            assert_eq!(app.send(request, "", body).0, expected, "{request}");
        }
        assert_eq!(app.saved().lines().count(), 1);
        assert!(app.events.try_recv().is_err());
    }

    #[test]
    fn refuses_other_websites() {
        let app = App::start();
        let port = app.address.port();
        for headers in [
            "Origin: https://example.com\r\n".to_owned(),
            "Origin: null\r\n".to_owned(),
            "Origin: http://localhost:3000\r\n".to_owned(),
            "Sec-Fetch-Site: cross-site\r\n".to_owned(),
            "Sec-Fetch-Site: same-site\r\n".to_owned(),
            format!("Host: example.com:{port}\r\n"),
            format!("Host: example.com:{port}\r\nOrigin: http://example.com:{port}\r\n"),
        ] {
            for request in [
                "POST /api/lines",
                "PUT /api/tabs",
                "GET /api/events",
                "GET /api/settings",
            ] {
                assert_eq!(app.send(request, &headers, NEW).0, 403, "{headers}");
            }
        }
        assert_eq!(app.saved(), "");

        let own = format!("Host: localhost:{port}\r\nOrigin: http://localhost:{port}\r\n");
        assert_eq!(app.send("POST /api/lines", &own, NEW).0, 201);
        let link = "Sec-Fetch-Site: cross-site\r\n";
        assert_eq!(app.send("GET /", link, "").0, 200);
    }

    #[test]
    fn edits_and_deletes() {
        let app = App::start();
        app.send("POST /api/lines", "", NEW);
        assert_eq!(app.send("PUT /api/lines/1", "", r#"{"text":"鍵"}"#).0, 204);
        assert!(app.saved().contains(r#""text":"鍵""#));
        assert_eq!(app.send("PUT /api/lines/2", "", r#"{"text":"鍵"}"#).0, 404);
        let to = r#"{"ids":[1],"game":"バイオ"}"#;
        assert_eq!(app.send("POST /api/move", "", to).0, 204);
        assert!(app.saved().contains(r#""game":"バイオ""#));
        let to = r#"{"ids":[1],"tab":"note"}"#;
        assert_eq!(app.send("POST /api/move", "", to).0, 204);
        assert!(app.saved().contains(r#""tab":"note","game":"バイオ""#));
        assert_eq!(app.send("POST /api/delete", "", "[1]").0, 204);
        assert_eq!(app.saved(), "");
        assert_eq!(app.send("POST /api/restore", "", "[1]").0, 204);
        assert!(app.saved().contains(r#""tab":"note""#));
    }

    #[test]
    fn accepts_the_label_of_older_mods() {
        let app = App::start();
        let body = r#"{"text":"鍵","label":"note"}"#;
        assert_eq!(app.send("POST /api/lines", "", body).0, 201);
        assert!(app.saved().contains(r#""tab":"note""#));
    }

    #[test]
    fn saves_the_tabs_of_mods() {
        let app = App::start();
        let good = r#"{"game":"バイオ","tabs":[{"id":"note","name":"Notes"}]}"#;
        assert_eq!(app.send("PUT /api/tabs", "", good).0, 204);
        let file = app.folder.path.join("tabs.json");
        assert!(fs::read_to_string(&file).unwrap().contains("バイオ"));

        let twice = r#"{"game":"バイオ","tabs":[{"id":"a","name":"A"},{"id":"a","name":"B"}]}"#;
        let (status, answer) = app.send("PUT /api/tabs", "", twice);
        assert_eq!(status, 400);
        assert!(answer.ends_with("two tabs have the id a"), "{answer}");
        assert_eq!(app.send("PUT /api/tabs", "", r#"{"game":"a"}"#).0, 400);

        assert_eq!(app.send("DELETE /api/tabs", "", r#""バイオ""#).0, 204);
        assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
    }

    #[test]
    fn decodes_names() {
        assert_eq!(decode("50%25%20A%2BB%20%E9%8D%B5"), "50% A+B 鍵");
        assert_eq!(decode("%"), "%");
        assert_eq!(decode("%zz%4"), "%zz%4");
    }

    #[test]
    fn changes_settings() {
        let app = App::start();
        let mut new = Config {
            shortcut: "Ctrl+F8".parse().ok(),
            language: Language::Other,
            port: app.address.port(),
            links: vec![Link {
                name: "辞書".to_owned(),
                url: "https://example.com/{text}".to_owned(),
            }],
            ..app.config()
        };
        assert_eq!(app.change_settings(&new).0, 204);
        assert_eq!(app.config(), new);
        assert!(matches!(app.events.try_recv(), Ok(Event::Changed(config)) if config == new));
        let shown = app.send("GET /api/settings", "", "").1;
        assert!(shown.contains(r#""shortcut":"Ctrl+F8""#) && shown.contains("辞書"));

        let saved = new.clone();
        new.links[0].url = "javascript:alert(1)".to_owned();
        assert_eq!(app.change_settings(&new).0, 400);
        let wrong = serde_json::to_string(&saved)
            .unwrap()
            .replace("Ctrl+F8", "Ctrl");
        let (status, answer) = app.send("PUT /api/settings", "", &wrong);
        assert_eq!(status, 400);
        assert!(answer.ends_with("for example Alt+Q"), "{answer}");
        assert_eq!(app.config(), saved);
        assert!(app.events.try_recv().is_err());
    }

    #[test]
    fn says_what_works() {
        let (status, answer) = App::start().send("GET /api/features", "", "");
        assert_eq!(status, 200);
        let expected = r#"{"grab":true,"shortcut":true,"recordingTakesFocus":false}"#;
        assert!(answer.ends_with(expected), "{answer}");
    }

    #[test]
    fn grabs_for_the_command() {
        let app = App::start();
        let other = "Origin: https://example.com\r\n";
        assert_eq!(app.send("POST /api/grab", other, "").0, 403);
        assert!(app.events.try_recv().is_err());
        assert_eq!(app.send("POST /api/grab", "", "").0, 204);
        assert!(matches!(app.events.try_recv(), Ok(Event::Grab)));

        let app = App::start_with(Features::default());
        assert_eq!(app.send("POST /api/grab", "", "").0, 501);
        assert!(app.events.try_recv().is_err());
    }

    #[test]
    fn records_a_shortcut() {
        let app = App::start();
        let press = |answer: Option<Shortcut>| {
            let request = app.connect("POST /api/shortcut", "", "");
            let Ok(Event::Record(sender)) = app.events.recv_timeout(Duration::from_secs(5)) else {
                panic!("nobody asked for a shortcut");
            };
            if let Some(answer) = answer {
                sender.send(answer).unwrap();
            }
            drop(sender);
            request.lines().map(Result::unwrap).collect::<String>()
        };
        let answer = press("Ctrl+F8".parse().ok());
        assert!(answer.contains("200 OK") && answer.ends_with("\"Ctrl+F8\""));
        assert!(press(None).contains(" 204 "));

        assert_eq!(app.send("DELETE /api/shortcut", "", "").0, 204);
        assert!(matches!(app.events.try_recv(), Ok(Event::StopRecording)));
        let other = "Origin: https://example.com\r\n";
        assert_eq!(app.send("POST /api/shortcut", other, "").0, 403);
        assert!(app.events.try_recv().is_err());
    }

    #[test]
    fn moves_to_another_port() {
        let mut app = App::start();
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let old = app.address;
        let new = other.local_addr().unwrap();
        let config = Config {
            port: new.port(),
            ..app.config()
        };
        let (status, answer) = app.change_settings(&config);
        assert_eq!(status, 400, "{answer}");
        assert_ne!(app.config().port, new.port());
        assert_eq!(app.send("GET /", "", "").0, 200);

        drop(other);
        let (status, answer) = app.change_settings(&config);
        assert_eq!(status, 204);
        assert!(answer.contains("Connection: close"));
        assert_eq!(app.config().port, new.port());
        app.address = new;
        assert_eq!(app.send("POST /api/lines", "", NEW).0, 201);
        // The old port becomes free for other programs.
        let is_free = (0..50).any(|_| {
            thread::sleep(Duration::from_millis(100));
            TcpListener::bind(old).is_ok()
        });
        assert!(is_free);
    }

    #[test]
    fn sends_new_text_to_open_pages() {
        let app = App::start();
        let mut page = app.connect("GET /api/events", "", "").lines();
        let mut next = || {
            page.by_ref()
                .map(|line| line.unwrap())
                .find(|line| line.starts_with("data: "))
                .unwrap()
        };
        assert!(next().contains(r#"{"type":"all","lines":[],"tabs":{}}"#));
        app.send("POST /api/lines", "", NEW);
        let added = next();
        assert!(added.contains("鍵を拾った") && added.contains(r#""grabbed":false"#));
    }
}
