//! The page in the browser, and the address where game mods send their text.
//!
//! Only programs on this computer can connect. Websites can try that too, from
//! the user's own browser, so requests that a different website has caused are
//! refused.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, mpsc::RecvTimeoutError},
    thread,
    time::Duration,
};

use anyhow::{Error, Result, anyhow};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::{
    config::{self, Config, Link},
    history::{History, NewLine, Source},
    ocr::Language,
    shortcut::Shortcut,
};

const MAX_BODY: u64 = 256 * 1024;

/// Writing something now and then is the only way to notice a closed page.
const HEARTBEAT: Duration = Duration::from_secs(15);

const RESTART_DELAY: Duration = Duration::from_millis(200);

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const SCRIPT: &str = "text/javascript; charset=utf-8";
const PNG: &str = "image/png";
const JSON: &str = "application/json";
const TEXT: &str = "text/plain; charset=utf-8";

pub struct Page {
    pub history: Arc<History>,
    /// The file with the links, which the page can change.
    pub config: PathBuf,
    pub shortcut: Shortcut,
    pub language: Language,
}

/// What the page needs to know.
#[derive(Serialize)]
struct Settings<'a> {
    shortcut: &'a Shortcut,
    language: Language,
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct NewText {
    text: String,
}

struct Reply {
    status: u16,
    kind: &'static str,
    body: Vec<u8>,
}

/// Serves the page in the background and returns its address.
pub fn start(page: Page, port: u16) -> Result<SocketAddr> {
    let server = Server::http((Ipv4Addr::LOCALHOST, port)).map_err(|error| anyhow!("{error}"))?;
    let address = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| anyhow!("the server has no address"))?;
    let page = Arc::new(page);
    thread::spawn(move || {
        let mut server = Ok(server);
        loop {
            if let Ok(server) = server {
                page.serve(&server, address.port());
            }
            // The server gives up after a single failed connection.
            thread::sleep(RESTART_DELAY);
            server = Server::http(address);
        }
    });
    Ok(address)
}

impl Page {
    fn serve(self: &Arc<Self>, server: &Server, port: u16) {
        for request in server.incoming_requests() {
            let page = self.clone();
            // A slow program must not keep the others waiting.
            thread::spawn(move || page.handle(request, port));
        }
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
        let mut response = Response::from_data(reply.body).with_status_code(reply.status);
        for (name, value) in [
            ("Content-Type", reply.kind),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
            (
                "Content-Security-Policy",
                "script-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
            ),
        ] {
            response.add_header(Header::from_bytes(name, value).expect("the header is valid"));
        }
        let _ = request.respond(response);
    }

    fn answer(&self, method: &Method, path: &str, request: &mut Request) -> Result<Reply, Reply> {
        let line = path.strip_prefix("/api/lines/");
        match (method, path) {
            (Method::Get, "/") => Ok(Reply::new(HTML, include_bytes!("../page/index.html"))),
            (Method::Get, "/page.css") => Ok(Reply::new(CSS, include_bytes!("../page/page.css"))),
            (Method::Get, "/page.js") => Ok(Reply::new(SCRIPT, include_bytes!("../page/page.js"))),
            (Method::Get, "/icon.png") => Ok(Reply::new(PNG, include_bytes!("../assets/icon.png"))),
            (Method::Get, "/api/settings") => {
                let settings = Settings {
                    shortcut: &self.shortcut,
                    language: self.language,
                    links: Config::load(&self.config)?.links,
                };
                Reply::json(200, &settings)
            }
            (Method::Put, "/api/links") => {
                let links: Vec<Link> = read_json(request)?;
                config::save_links(&self.config, &links)?;
                Ok(Reply::done())
            }
            (Method::Post, "/api/lines") => {
                let new: NewLine = read_json(request)?;
                Reply::json(201, &self.history.add(new, Source::Mod)?)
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

    /// Keeps the connection open and sends every change.
    fn send_events(&self, request: Request) -> std::io::Result<()> {
        let events = self.history.listen();
        let mut page = request.into_writer();
        page.write_all(
            b"HTTP/1.1 200 OK\r\n\
            Content-Type: text/event-stream\r\n\
            Cache-Control: no-store\r\n\
            Connection: close\r\n\r\n\
            retry: 1000\n\n",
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
        net::TcpStream,
    };

    use super::*;
    use crate::test_folder::TestFolder;

    struct App {
        address: SocketAddr,
        folder: TestFolder,
    }

    impl App {
        fn start() -> Self {
            let mut app = Self {
                address: (Ipv4Addr::LOCALHOST, 0).into(),
                folder: TestFolder::new(),
            };
            app.address = app.start_page(0).unwrap();
            app
        }

        fn start_page(&self, port: u16) -> Result<SocketAddr> {
            let config = self.folder.path.join("config.toml");
            fs::write(&config, "").unwrap();
            let page = Page {
                history: Arc::new(History::open(self.folder.path.join("history.jsonl")).unwrap()),
                config,
                shortcut: "Alt+Q".parse()?,
                language: Language::Japanese,
            };
            start(page, port)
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

    const NEW: &str = r#"{"text":"鍵を拾った","label":"cutscene"}"#;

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
            (r#"{"text":"a","lable":"b"}"#, 400),
            (&format!(r#"{{"text":"{}"}}"#, "a".repeat(300_000)), 413),
        ] {
            assert_eq!(app.send("POST /api/lines", "", body).0, expected);
        }
        assert_eq!(app.saved().lines().count(), 1);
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
            for request in ["POST /api/lines", "GET /api/events", "GET /api/settings"] {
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
        assert_eq!(app.send("POST /api/delete", "", "[1]").0, 204);
        assert_eq!(app.saved(), "");
        assert_eq!(app.send("POST /api/restore", "", "[1]").0, 204);
        assert!(app.saved().contains(r#""label":"cutscene""#));
    }

    #[test]
    fn reports_a_used_port() {
        let app = App::start();
        assert!(app.start_page(app.address.port()).is_err());
    }

    #[test]
    fn saves_links() {
        let app = App::start();
        let links = r#"[{"name":"辞書","url":"https://example.com/{text}"}]"#;
        assert_eq!(app.send("PUT /api/links", "", links).0, 204);
        assert!(app.send("GET /api/settings", "", "").1.contains(links));
        let config = fs::read_to_string(app.folder.path.join("config.toml")).unwrap();
        assert!(config.contains("https://example.com/{text}"));
        let bad = r#"[{"name":"a","url":"javascript:alert(1)"}]"#;
        assert_eq!(app.send("PUT /api/links", "", bad).0, 400);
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
        assert!(next().contains(r#"{"type":"all","lines":[]}"#));
        app.send("POST /api/lines", "", NEW);
        let added = next();
        assert!(added.contains("鍵を拾った") && added.contains(r#""grabbed":false"#));
    }
}
