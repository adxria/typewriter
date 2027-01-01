//! What the program does when it is started with a word behind its name.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

use anyhow::{Context, Result, ensure};

use crate::config::{Config, Paths};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Lets the running app freeze the screen, as if the user had pressed the shortcut. For
/// desktops where only their own settings can connect a key with something.
pub fn grab() -> Result<()> {
    let config = Config::load(&Paths::find()?.config)?;
    ask(config.port, "/api/grab").context("could not grab text")
}

fn ask(port: u16, path: &str) -> Result<()> {
    let mut connection = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .context("typewriter is not running. Start it first")?;
    connection.set_read_timeout(Some(TIMEOUT))?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    connection.write_all(request.as_bytes())?;
    let mut answer = String::new();
    connection.read_to_string(&mut answer)?;
    let is_done = answer
        .split(' ')
        .nth(1)
        .is_some_and(|status| status.starts_with('2'));
    let reason = answer.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    ensure!(is_done, "typewriter answered: {reason}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    fn answer_with(answer: &'static str) -> Result<()> {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let running = thread::spawn(move || {
            let (mut connection, _) = server.accept().unwrap();
            let mut request = [0; 1024];
            let length = connection.read(&mut request).unwrap();
            connection.write_all(answer.as_bytes()).unwrap();
            String::from_utf8_lossy(&request[..length]).into_owned()
        });
        let result = ask(port, "/api/grab");
        assert!(running.join().unwrap().starts_with("POST /api/grab "));
        result
    }

    #[test]
    fn passes_on_what_the_app_answers() {
        assert!(answer_with("HTTP/1.1 204 No Content\r\n\r\n").is_ok());
        let error = answer_with("HTTP/1.1 501 Not Implemented\r\n\r\nno screen").unwrap_err();
        assert!(error.to_string().ends_with("no screen"), "{error}");
    }
}
