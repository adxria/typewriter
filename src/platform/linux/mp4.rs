//! Writes M4A files with Opus sound, as described in "Encapsulation of Opus in ISO Base
//! Media File Format".

use anyhow::Result;

pub struct Track<'a> {
    /// Frames in one second.
    pub rate: u32,
    /// How many frames can be heard.
    pub frames: u32,
    /// How many frames come before them and are left out.
    pub delay: u16,
    /// How many frames each packet has.
    pub packet: u32,
    pub packets: &'a [Vec<u8>],
}

/// No rotation and no scaling, which matters only for videos.
const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

const LANGUAGE_UNKNOWN: u16 = 0x55c4;
const FULL_VOLUME: u16 = 0x100;
const TRACK: u32 = 1;

/// Everything about the track comes first, so that playing can start at once.
pub fn file(track: &Track) -> Result<Vec<u8>> {
    let sizes: Vec<u32> = track
        .packets
        .iter()
        .map(|packet| packet.len().try_into())
        .collect::<Result<_, _>>()?;
    let kind = chunk(b"ftyp", |file| {
        file.extend(b"M4A ");
        number(file, 0);
        file.extend(b"M4A isomiso2mp42");
    });
    // The position of the sound does not change the size of what is before it.
    let start = kind.len() + about(track, &sizes, 0).len() + 8;
    let mut file = kind;
    file.extend(about(track, &sizes, start.try_into()?));
    file.extend(chunk(b"mdat", |file| {
        file.extend(track.packets.iter().flatten());
    }));
    Ok(file)
}

fn about(track: &Track, sizes: &[u32], start: u32) -> Vec<u8> {
    let all_frames = track.packet * sizes.len() as u32;
    let movie = full(b"mvhd", 0, |file| {
        // Created and changed at an unknown time.
        numbers(file, &[0, 0, track.rate, track.frames, 0x1_0000]);
        short(file, FULL_VOLUME);
        file.extend([0; 10]);
        numbers(file, &MATRIX);
        numbers(file, &[0; 6]);
        number(file, TRACK + 1);
    });
    // The track is used and part of the movie.
    let header = full(b"tkhd", 3, |file| {
        numbers(file, &[0, 0, TRACK, 0, track.frames, 0, 0]);
        // Its layer and its group.
        number(file, 0);
        short(file, FULL_VOLUME);
        short(file, 0);
        numbers(file, &MATRIX);
        // Its width and height.
        numbers(file, &[0, 0]);
    });
    let edit = chunk(b"edts", |file| {
        file.extend(full(b"elst", 0, |file| {
            numbers(file, &[1, track.frames, track.delay.into(), 0x1_0000]);
        }));
    });
    let media = chunk(b"mdia", |file| {
        file.extend(full(b"mdhd", 0, |file| {
            numbers(file, &[0, 0, track.rate, all_frames]);
            short(file, LANGUAGE_UNKNOWN);
            short(file, 0);
        }));
        file.extend(full(b"hdlr", 0, |file| {
            number(file, 0);
            file.extend(b"soun");
            file.extend([0; 13]);
        }));
        file.extend(chunk(b"minf", |file| {
            file.extend(full(b"smhd", 0, |file| number(file, 0)));
            file.extend(chunk(b"dinf", |file| {
                file.extend(full(b"dref", 0, |file| {
                    number(file, 1);
                    // The sound is in this file.
                    file.extend(full(b"url ", 1, |_| {}));
                }));
            }));
            file.extend(table(track, sizes, start));
        }));
    });
    chunk(b"moov", |file| {
        file.extend(movie);
        file.extend(chunk(b"trak", |file| {
            file.extend(header);
            file.extend(edit);
            file.extend(media);
        }));
    })
}

/// Says where each packet is and what is in it.
fn table(track: &Track, sizes: &[u32], start: u32) -> Vec<u8> {
    let count = sizes.len() as u32;
    let format = chunk(b"Opus", |file| {
        file.extend([0; 6]);
        short(file, 1);
        file.extend([0; 8]);
        // Two channels with 16 bits.
        short(file, 2);
        short(file, 16);
        number(file, 0);
        number(file, track.rate << 16);
        file.extend(chunk(b"dOps", |file| {
            file.extend([0, 2]);
            short(file, track.delay);
            number(file, track.rate);
            // Not louder, and the usual order of the channels.
            file.extend([0; 3]);
        }));
    });
    chunk(b"stbl", |file| {
        file.extend(full(b"stsd", 0, |file| {
            number(file, 1);
            file.extend(format);
        }));
        file.extend(full(b"stts", 0, |file| {
            numbers(file, &[1, count, track.packet]);
        }));
        // All packets are in one piece.
        file.extend(full(b"stsc", 0, |file| numbers(file, &[1, 1, count, 1])));
        file.extend(full(b"stsz", 0, |file| {
            numbers(file, &[0, count]);
            numbers(file, sizes);
        }));
        file.extend(full(b"stco", 0, |file| numbers(file, &[1, start])));
    })
}

/// A part of the file: its size, its name and its content.
fn chunk(name: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut chunk = vec![0; 4];
    chunk.extend(name);
    fill(&mut chunk);
    let size = chunk.len() as u32;
    chunk[..4].copy_from_slice(&size.to_be_bytes());
    chunk
}

/// A part that also has a version, which is always 0, and flags.
fn full(name: &[u8; 4], flags: u32, fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    chunk(name, |file| {
        number(file, flags);
        fill(file);
    })
}

fn short(file: &mut Vec<u8>, value: u16) {
    file.extend(value.to_be_bytes());
}

fn number(file: &mut Vec<u8>, value: u32) {
    file.extend(value.to_be_bytes());
}

fn numbers(file: &mut Vec<u8>, values: &[u32]) {
    file.extend(values.iter().flat_map(|value| value.to_be_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_to_the_sound() {
        let packets = [vec![1, 2, 3], vec![4, 5]];
        let file = file(&Track {
            rate: 48_000,
            frames: 1000,
            delay: 312,
            packet: 960,
            packets: &packets,
        })
        .unwrap();
        let find = |name: &[u8]| {
            let index = file.windows(4).position(|part| part == name);
            index.unwrap() + 4
        };
        let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let sound = number(find(b"stco") + 8);
        assert_eq!(sound, find(b"mdat"));
        assert_eq!(file[sound..], [1, 2, 3, 4, 5]);
        assert_eq!(number(find(b"stsz") + 12), 3);
        assert_eq!(number(find(b"stsz") + 16), 2);

        // The outer parts fill the whole file.
        let mut position = 0;
        while position < file.len() {
            position += number(position);
        }
        assert_eq!(position, file.len());
    }
}
