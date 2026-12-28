//! Adds the sound of a game to its lines on a background thread. While the game
//! speaks, the latest sound is kept in memory. It is cut a moment after something
//! has happened to a line, because the sound comes later than the text.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Error, Result};
use serde::Deserialize;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

use crate::{
    aac::to_m4a,
    history::{History, Line},
    loopback,
    media::Kind,
    soundtrack::{Frame, LOOKAHEAD, Packet, Soundtrack, Take},
};

/// How often this looks at the new sound.
const PAUSE: Duration = Duration::from_millis(50);

/// The next line usually follows soon. After this time without one, the game is no
/// longer recorded.
const IDLE_TIME: Duration = Duration::from_secs(60);

/// News about a line can arrive this late.
const MARGIN: Duration = Duration::from_secs(1);

/// Longer pieces of a line are cut off, because then its end was probably lost.
const LONGEST: Duration = Duration::from_secs(60);

/// What a game mod says about a line that it has sent.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Moment {
    Paused,
    Continued,
    Ended,
}

pub enum News {
    /// The program with this number speaks a new line.
    Started(Line, u32),
    /// Something has happened to the line with this id.
    Changed(u64, Moment),
}

pub struct Recorder {
    news: Sender<(Instant, News)>,
}

impl Recorder {
    /// `complain` is called from the background thread, but not again before
    /// another line has worked.
    pub fn start(history: Arc<History>, complain: impl Fn(Error) + Send + 'static) -> Self {
        let (news, queue) = mpsc::channel();
        thread::spawn(move || {
            // The game comes first. Sound also works with the normal priority.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
            loopback::prepare_thread();
            work(&queue, &history, complain);
        });
        Self { news }
    }

    pub fn tell(&self, time: Instant, news: News) {
        // This only fails if the thread has crashed.
        let _ = self.news.send((time, news));
    }
}

/// One game while it is being recorded.
struct Session {
    process: u32,
    /// Ends when the game is closed.
    packets: Receiver<Result<Packet>>,
    track: Soundtrack,
    /// News that needs more sound.
    waiting: VecDeque<(Instant, News)>,
    takes: Vec<(Line, Take)>,
    /// When a recorded line has started or ended last.
    used: Instant,
}

fn work(queue: &Receiver<(Instant, News)>, history: &History, complain: impl Fn(Error)) {
    let mut session: Option<Session> = None;
    let mut has_failed = false;
    loop {
        let news = match session {
            Some(_) => queue.recv_timeout(PAUSE),
            None => queue.recv().map_err(RecvTimeoutError::from),
        };
        let mut finished = Vec::new();
        let mut result = Ok(());
        match news {
            Ok((time, news)) => {
                if let News::Started(_, process) = news
                    && session.as_ref().is_none_or(|it| it.process != process)
                {
                    let old = session.replace(Session::open(process));
                    finished.extend(old.map(Session::close).unwrap_or_default());
                }
                if let Some(session) = &mut session {
                    // The mod also says this about lines that are not recorded.
                    if matches!(news, News::Started(..)) {
                        session.used = time;
                    }
                    session.waiting.push_back((time, news));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some(current) = &mut session {
            let is_open = current.listen().unwrap_or_else(|error| {
                result = Err(error);
                false
            });
            finished.extend(current.update(Instant::now()));
            if !is_open || current.is_idle() {
                finished.extend(session.take().map(Session::close).unwrap_or_default());
            }
        }
        for (line, sound) in finished {
            let saved = to_m4a(&sound)
                .context("could not compress the sound")
                .and_then(|file| history.add_file(Kind::Sound, &line, &file));
            has_failed &= saved.is_err();
            result = result.and(saved);
        }
        if let Err(error) = result {
            if !has_failed {
                complain(error);
            }
            has_failed = true;
        }
    }
}

impl Session {
    fn open(process: u32) -> Self {
        Self {
            process,
            packets: loopback::listen(process),
            track: Soundtrack::default(),
            waiting: VecDeque::new(),
            takes: Vec::new(),
            used: Instant::now(),
        }
    }

    /// Returns whether more sound can come.
    fn listen(&mut self) -> Result<bool> {
        loop {
            match self.packets.try_recv() {
                Ok(packet) => self.track.add(packet?),
                Err(TryRecvError::Empty) => return Ok(true),
                Err(TryRecvError::Disconnected) => return Ok(false),
            }
        }
    }

    /// Nobody has spoken for a while, and no line is waiting for the end of a
    /// pause.
    fn is_idle(&self) -> bool {
        self.takes.is_empty() && self.used.elapsed() > IDLE_TIME
    }

    /// Cuts what is ready and forgets sound that is no longer needed.
    fn update(&mut self, now: Instant) -> Vec<(Line, Vec<Frame>)> {
        let mut finished = Vec::new();
        let is_ready = |(time, _): &mut (Instant, News)| *time + LOOKAHEAD <= now;
        while let Some((time, news)) = self.waiting.pop_front_if(is_ready) {
            finished.extend(self.apply(time, news));
        }
        let is_too_long = |take: &Take| take.from().is_some_and(|from| from + LONGEST < now);
        while let Some(index) = self.takes.iter().position(|(_, take)| is_too_long(take)) {
            finished.extend(self.end(index, now));
        }
        let needed = self.takes.iter().filter_map(|(_, take)| take.from());
        let waiting = self.waiting.front().map(|(time, _)| *time);
        let oldest = needed.chain(waiting).fold(now, Instant::min);
        self.track.forget_before(oldest - MARGIN);
        finished
    }

    fn apply(&mut self, time: Instant, news: News) -> Option<(Line, Vec<Frame>)> {
        let (id, moment) = match news {
            News::Started(line, _) => {
                self.takes.push((line, Take::start(time)));
                return None;
            }
            News::Changed(id, moment) => (id, moment),
        };
        // The user may have turned sound off when the line started.
        let index = self.takes.iter().position(|(line, _)| line.id == id)?;
        let take = &mut self.takes[index].1;
        match moment {
            Moment::Paused => take.pause(&self.track, time),
            Moment::Continued => take.resume(&self.track, time),
            Moment::Ended => return self.end(index, time),
        }
        None
    }

    fn end(&mut self, index: usize, time: Instant) -> Option<(Line, Vec<Frame>)> {
        self.used = time;
        let (line, take) = self.takes.swap_remove(index);
        Some((line, take.end(&self.track, time)?))
    }

    /// Ends everything at once, because no more sound will come.
    fn close(mut self) -> Vec<(Line, Vec<Frame>)> {
        let mut finished = Vec::new();
        while let Some((time, news)) = self.waiting.pop_front() {
            finished.extend(self.apply(time, news));
        }
        while !self.takes.is_empty() {
            finished.extend(self.end(0, Instant::now()));
        }
        finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session that has already received ten seconds of sound.
    fn session(start: Instant) -> Session {
        let mut track = Soundtrack::default();
        for index in 0..1000 {
            track.add(Packet {
                time: start + Duration::from_millis(index * 10),
                frames: vec![[1000; 2]; 480],
            });
        }
        Session {
            process: 0,
            packets: mpsc::channel().1,
            track,
            waiting: VecDeque::new(),
            takes: Vec::new(),
            used: start,
        }
    }

    fn line(id: u64) -> Line {
        let json = format!(r#"{{"id":{id},"time":0,"text":"text"}}"#);
        serde_json::from_str(&json).unwrap()
    }

    /// The ids of the lines and how many tenths of a second they have.
    fn describe(finished: Vec<(Line, Vec<Frame>)>) -> Vec<(u64, usize)> {
        let describe = |(line, sound): (Line, Vec<Frame>)| (line.id, sound.len() / 4800);
        finished.into_iter().map(describe).collect()
    }

    #[test]
    fn records_lines_at_the_same_time() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut session = session(start);
        session.waiting.extend([
            (at(1), News::Started(line(1), 0)),
            (at(2), News::Started(line(2), 0)),
            (at(3), News::Changed(1, Moment::Ended)),
            // The sound was turned off when this line started.
            (at(3), News::Changed(9, Moment::Ended)),
            (at(4), News::Changed(2, Moment::Ended)),
        ]);
        // The sound after the end is still missing.
        assert_eq!(describe(session.update(at(3))), []);
        assert_eq!(describe(session.update(at(4))), [(1, 22)]);
        assert_eq!(describe(session.update(at(5))), [(2, 22)]);
        assert!(session.takes.is_empty());
    }

    #[test]
    fn keeps_what_was_heard_before_the_game_was_closed() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut session = session(start);
        session.waiting.extend([
            (at(1), News::Started(line(1), 0)),
            (at(3), News::Changed(1, Moment::Paused)),
        ]);
        assert_eq!(describe(session.close()), [(1, 20)]);
    }

    #[test]
    fn gives_up_on_a_line_without_an_end() {
        let start = Instant::now();
        let mut session = session(start);
        session
            .waiting
            .push_back((start, News::Started(line(1), 0)));
        assert_eq!(describe(session.update(start + LONGEST)), []);
        let later = start + LONGEST + Duration::from_secs(1);
        assert_eq!(describe(session.update(later)), [(1, 99)]);
    }
}
