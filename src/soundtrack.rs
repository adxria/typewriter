//! Cuts the sound of a line out of the sound of a game.

use std::{
    collections::VecDeque,
    f32::consts::FRAC_PI_2,
    ops::Range,
    time::{Duration, Instant},
};

/// Frames in one second.
pub const RATE: u32 = 48_000;

/// The sound of the left and the right side at one moment.
pub type Frame = [i16; 2];

/// How much sound has to be there after something has happened to a line, so that
/// the right place for a cut can be found.
pub const LOOKAHEAD: Duration = Duration::from_millis(650);

// Games play a sound about 0.1 seconds after they have shown the text for it.

/// Leaves out the end of the line before.
const START: Duration = Duration::from_millis(50);
const END: Duration = Duration::from_millis(250);
/// The game becomes silent in this time after a pause has started.
const SILENT: Range<u64> = 90..150;
/// The piece before a pause ends a little earlier than the quietest moment.
const EARLIER: Duration = Duration::from_millis(6);
/// The sound comes back in this time after a pause.
const LOUD: Range<u64> = 80..565;
/// How many milliseconds it has to stay loud, because a menu can click before it.
const CLICK: usize = 100;
/// The usual time if the sound does not come back like this.
const USUAL: usize = 40;
/// It can be this much quieter than before, in decibels.
const QUIETER: f32 = 8.0;

/// Skipping a scene looks like a short pause before the line ends. What follows is
/// not part of the line.
const SKIP: Duration = Duration::from_millis(400);

/// Two pieces play at the same time for this many frames, so that nothing clicks.
const OVERLAP: usize = 480;
const FADE: usize = 240;

const MILLISECOND: usize = RATE as usize / 1000;

/// Quieter lines have no sound worth saving.
const SILENCE: u16 = 50;

pub struct Packet {
    /// When its first frame was played.
    pub time: Instant,
    pub frames: Vec<Frame>,
}

/// The latest sound of a game.
#[derive(Default)]
pub struct Soundtrack(VecDeque<Packet>);

impl Soundtrack {
    pub fn add(&mut self, packet: Packet) {
        self.0.push_back(packet);
    }

    pub fn forget_before(&mut self, time: Instant) {
        while self.0.pop_front_if(|packet| packet.end() < time).is_some() {}
    }

    fn between(&self, from: Instant, to: Instant) -> Vec<Frame> {
        let mut frames = Vec::new();
        for packet in &self.0 {
            let index = |time| frames_in(time_between(packet.time, time)).min(packet.frames.len());
            frames.extend(
                packet
                    .frames
                    .get(index(from)..index(to))
                    .unwrap_or_default(),
            );
        }
        frames
    }
}

impl Packet {
    fn end(&self) -> Instant {
        self.time + duration_of(self.frames.len())
    }
}

/// The sound of one line while it is being recorded.
pub struct Take {
    /// Everything before the last pause.
    done: Vec<Frame>,
    state: State,
    /// How loud the game was before the last pause.
    loudness: f32,
}

#[derive(Clone, Copy)]
enum State {
    /// The current piece starts at the first time. The second one is the end of
    /// the pause before it.
    Playing(Instant, Option<Instant>),
    Paused,
}

impl Take {
    pub fn start(time: Instant) -> Self {
        Self {
            done: Vec::new(),
            state: State::Playing(time + START, None),
            loudness: f32::MIN,
        }
    }

    /// Since when the sound is still needed, or nothing during a pause.
    pub fn from(&self) -> Option<Instant> {
        match self.state {
            State::Playing(from, _) => Some(from),
            State::Paused => None,
        }
    }

    pub fn pause(&mut self, track: &Soundtrack, time: Instant) {
        let State::Playing(from, _) = self.state else {
            return;
        };
        self.state = State::Paused;
        let before = track.between(time - Duration::from_millis(100), after(time, 80));
        self.loudness = median(&levels(&before));
        let search = levels(&track.between(after(time, SILENT.start), after(time, SILENT.end)));
        let quietest = (0..search.len()).min_by(|&a, &b| search[a].total_cmp(&search[b]));
        let end = after(time, SILENT.start + quietest.unwrap_or(0) as u64) - EARLIER;
        self.append(&track.between(from, end));
    }

    pub fn resume(&mut self, track: &Soundtrack, time: Instant) {
        if self.from().is_some() {
            return;
        }
        let enough = self.loudness - QUIETER;
        let search = levels(&track.between(after(time, LOUD.start), after(time, LOUD.end)));
        let found = search
            .windows(CLICK)
            .position(|next| next[0] >= enough && median(next) >= enough);
        let from = after(time, LOUD.start + found.unwrap_or(USUAL) as u64);
        self.state = State::Playing(from, Some(time));
    }

    /// Returns nothing if there is nothing to hear.
    pub fn end(mut self, track: &Soundtrack, time: Instant) -> Option<Vec<Frame>> {
        if let State::Playing(from, resumed) = self.state
            && resumed.is_none_or(|resumed| time_between(resumed, time) >= SKIP)
        {
            self.append(&track.between(from, time + END));
        }
        let mut sound = self.done;
        let is_loud = |side: &i16| side.unsigned_abs() > SILENCE;
        if !sound.iter().flatten().any(is_loud) {
            return None;
        }
        let last = sound.len() - 1;
        for index in 0..FADE.min(sound.len()) {
            let volume = index as f32 / FADE as f32;
            sound[index] = mix([(sound[index], volume)]);
            sound[last - index] = mix([(sound[last - index], volume)]);
        }
        Some(sound)
    }

    fn append(&mut self, piece: &[Frame]) {
        let overlap = OVERLAP.min(self.done.len()).min(piece.len());
        let start = self.done.len() - overlap;
        for (index, &frame) in piece[..overlap].iter().enumerate() {
            let angle = (index as f32 + 0.5) / overlap as f32 * FRAC_PI_2;
            let before = &mut self.done[start + index];
            *before = mix([(*before, angle.cos()), (frame, angle.sin())]);
        }
        self.done.extend(&piece[overlap..]);
    }
}

fn after(time: Instant, milliseconds: u64) -> Instant {
    time + Duration::from_millis(milliseconds)
}

/// Zero if `to` is before `from`.
fn time_between(from: Instant, to: Instant) -> Duration {
    to.saturating_duration_since(from)
}

fn frames_in(time: Duration) -> usize {
    (time.as_secs_f64() * f64::from(RATE)).round() as usize
}

pub fn duration_of(frames: usize) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(RATE))
}

fn mix<const N: usize>(parts: [(Frame, f32); N]) -> Frame {
    [0, 1].map(|side| {
        let sum: f32 = parts
            .iter()
            .map(|(frame, volume)| f32::from(frame[side]) * volume)
            .sum();
        // Numbers that are too large become the largest one.
        sum.round() as i16
    })
}

/// How loud the next 5 milliseconds are, for every millisecond.
fn levels(sound: &[Frame]) -> Vec<f32> {
    sound
        .windows(5 * MILLISECOND)
        .step_by(MILLISECOND)
        .map(|frames| {
            let sum: f32 = frames
                .iter()
                .flatten()
                .map(|&side| f32::from(side) * f32::from(side))
                .sum();
            10.0 * (sum / frames.len() as f32 + 1e-3).log10()
        })
        .collect()
}

fn median(levels: &[f32]) -> f32 {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or(f32::MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: i16 = 8000;

    /// A game that is as loud as this says at every millisecond.
    fn play(start: Instant, volume: impl Fn(u64) -> i16) -> Soundtrack {
        let mut track = Soundtrack::default();
        for packet in 0..1000 {
            let frames = (0..480).map(|index| {
                let volume = volume(packet * 10 + index / 48);
                let sign = if index / 24 % 2 == 0 { 1 } else { -1 };
                [volume * sign; 2]
            });
            track.add(Packet {
                time: after(start, packet * 10),
                frames: frames.collect(),
            });
        }
        track
    }

    fn milliseconds(sound: &[Frame]) -> usize {
        sound.len() / MILLISECOND
    }

    /// The longest time without sound.
    fn longest_silence(sound: &[Frame]) -> usize {
        let quiet = sound.split(|frame| frame[0].abs() > LOUD / 4);
        quiet.map(milliseconds).max().unwrap_or(0)
    }

    #[test]
    fn cuts_a_line_out() {
        let start = Instant::now();
        // The lines before and after are louder.
        let track = play(start, |time| match time {
            1050..3250 => LOUD,
            _ => LOUD * 2,
        });
        let take = Take::start(after(start, 1000));
        let sound = take.end(&track, after(start, 3000)).unwrap();
        assert_eq!(milliseconds(&sound), 2200);
        assert!(sound.iter().all(|frame| frame[0].abs() <= LOUD));
        assert_eq!((sound[0], sound[sound.len() - 1]), ([0, 0], [0, 0]));
    }

    #[test]
    fn leaves_out_pauses() {
        let start = Instant::now();
        // The pause lasts from 2000 to 5000. The menu makes a sound after it has
        // opened and a short click before it closes.
        let track = play(start, |time| match time {
            2120..2140 | 2400..5090 | 5110..5200 => 0,
            2140..2400 => LOUD * 2,
            _ => LOUD,
        });
        let mut take = Take::start(after(start, 1000));
        take.pause(&track, after(start, 2000));
        assert_eq!(take.from(), None);
        take.resume(&track, after(start, 5000));
        let sound = take.end(&track, after(start, 6000)).unwrap();
        assert!(longest_silence(&sound) <= 5, "{}", longest_silence(&sound));
        // The sound was there from 1050 to 2120 and from 5200 to 6250.
        assert!(
            (2090..=2125).contains(&milliseconds(&sound)),
            "{}",
            milliseconds(&sound)
        );
        assert!(sound.iter().all(|frame| frame[0].abs() < LOUD * 3 / 2));
    }

    #[test]
    fn ends_where_the_user_has_skipped() {
        let start = Instant::now();
        let track = play(start, |_| LOUD);
        for resumed in [None, Some(2300)] {
            let mut take = Take::start(after(start, 1000));
            take.pause(&track, after(start, 2000));
            if let Some(time) = resumed {
                take.resume(&track, after(start, time));
            }
            let sound = take.end(&track, after(start, 2500)).unwrap();
            assert!((1030..1100).contains(&milliseconds(&sound)));
        }
    }

    #[test]
    fn saves_no_silence() {
        let start = Instant::now();
        let end = after(start, 2000);
        assert!(Take::start(start).end(&play(start, |_| 10), end).is_none());
        assert!(
            Take::start(start)
                .end(&Soundtrack::default(), end)
                .is_none()
        );
    }

    #[test]
    fn forgets_old_sound() {
        let start = Instant::now();
        let mut track = play(start, |_| LOUD);
        track.forget_before(after(start, 5000));
        let sound = track.between(start, after(start, 6000));
        assert_eq!(milliseconds(&sound), 1010);
    }
}
