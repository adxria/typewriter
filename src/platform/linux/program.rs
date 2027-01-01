//! Finds programs by their number.
//!
//! Windows games run with Wine, which Proton is based on. A mod inside of such a game
//! only knows the number that Wine has given to the game, which means nothing to the
//! rest of the system. But the connection of the mod says which program it belongs to.

use std::{
    fs,
    net::SocketAddr,
    path::Path,
    sync::{Mutex, PoisonError},
};

/// Wine runs this for all of its programs. It shares their connections. In Debian, the
/// name ends with a number.
const WINE_SERVER: &str = "wineserver";

/// The program that a mod means with `process`. `sender` is the address of the mod's
/// end of the connection, which must still be open, and `port` the port of the page.
///
/// For a mod that runs in Wine, this is always the program that has sent the request.
/// Returns nothing if it is not clear, so that nothing else is recorded instead.
pub fn program_of(process: u32, sender: Option<SocketAddr>, port: u16) -> Option<u32> {
    /// Looking at every program takes a while, and the next line usually comes from the
    /// same one.
    static LAST: Mutex<Option<u32>> = Mutex::new(None);

    let connection = connection(sender?.port(), port)?;
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(game) = last.filter(|&game| has_file(game, &connection)) {
        return Some(game);
    }
    let users: Vec<u32> = programs()
        .filter(|&program| has_file(program, &connection))
        .collect();
    let is_server =
        |program: &u32| name_of(*program).is_some_and(|name| name.starts_with(WINE_SERVER));
    if users.iter().any(is_server) {
        *last = users.into_iter().find(|program| !is_server(program));
        *last
    } else {
        // Without Wine, every program sees the same numbers.
        (!users.is_empty()).then_some(process)
    }
}

/// Whether a program is `ancestor` or was started by it.
pub fn belongs_to(program: u32, ancestor: u32) -> bool {
    let mut current = Some(program);
    while let Some(program) = current.filter(|&program| program > 1) {
        if program == ancestor {
            return true;
        }
        current = parent_of(program);
    }
    false
}

pub fn is_running(program: u32) -> bool {
    Path::new(&format!("/proc/{program}")).exists()
}

/// How an open connection between two ports of this computer is called in the list of
/// open files of a program.
fn connection(from: u16, to: u16) -> Option<String> {
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .find_map(|table| find_connection(&table, from, to))
        .map(|number| format!("socket:[{number}]"))
}

/// The table has one connection on each line, with the addresses in the second and
/// third column and the number in the tenth.
fn find_connection(table: &str, from: u16, to: u16) -> Option<u64> {
    let has_port = |address: Option<&str>, port| {
        let number = address.and_then(|address| address.rsplit(':').next());
        number.and_then(|number| u16::from_str_radix(number, 16).ok()) == Some(port)
    };
    table.lines().skip(1).find_map(|line| {
        let mut columns = line.split_whitespace().skip(1);
        let is_wanted = has_port(columns.next(), from) && has_port(columns.next(), to);
        let number = columns.nth(6)?.parse().ok()?;
        // Closed connections have no number.
        (is_wanted && number != 0).then_some(number)
    })
}

fn programs() -> impl Iterator<Item = u32> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
}

/// Programs of other users keep their files secret, so they never have it.
fn has_file(program: u32, name: &str) -> bool {
    fs::read_dir(format!("/proc/{program}/fd"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|file| fs::read_link(file.path()).is_ok_and(|target| target == Path::new(name)))
}

fn name_of(program: u32) -> Option<String> {
    let name = fs::read_to_string(format!("/proc/{program}/comm")).ok()?;
    Some(name.trim_end().to_owned())
}

fn parent_of(program: u32) -> Option<u32> {
    let status = fs::read_to_string(format!("/proc/{program}/status")).ok()?;
    let parent = status.lines().find_map(|line| line.strip_prefix("PPid:"))?;
    parent.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use std::{
        net::{TcpListener, TcpStream},
        process,
    };

    use super::*;

    #[test]
    fn finds_connections() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   \
            0: 0100007F:1CCD 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 11 1 0 100 0 0 10 0\n   \
            1: 0100007F:1CCD 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 22 1 0 20 4 30 10 -1\n   \
            2: 0100007F:C350 0100007F:1CCD 01 00000000:00000000 00:00000000 00000000  1000        0 33 1 0 20 4 30 10 -1\n   \
            3: 0100007F:C351 0100007F:1CCD 06 00000000:00000000 00:00000000 00000000     0        0 0 3 0\n";
        assert_eq!(find_connection(table, 0xC350, 0x1CCD), Some(33));
        assert_eq!(find_connection(table, 0x1CCD, 0xC350), Some(22));
        assert_eq!(find_connection(table, 0xC351, 0x1CCD), None);
        assert_eq!(find_connection(table, 1, 2), None);
    }

    #[test]
    fn believes_programs_without_wine() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (_other_end, sender) = listener.accept().unwrap();
        assert_eq!(program_of(42, Some(sender), port), Some(42));

        assert_eq!(program_of(42, None, port), None);
        drop(stream);
        drop(listener);
        let nobody = "127.0.0.1:1".parse().unwrap();
        assert_eq!(program_of(42, Some(nobody), port), None);
    }

    #[test]
    fn knows_who_has_started_a_program() {
        let own = process::id();
        let mut child = process::Command::new("sleep").arg("10").spawn().unwrap();
        assert!(belongs_to(own, own));
        assert!(belongs_to(child.id(), own));
        assert!(!belongs_to(own, child.id()));
        assert!(is_running(child.id()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!is_running(child.id()));
    }
}
