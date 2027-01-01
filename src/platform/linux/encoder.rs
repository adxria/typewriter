//! Compresses sound with Opus, which every browser can play.

use std::{ffi::CStr, ptr::NonNull};

use anyhow::{Context, Result, ensure};
use opusic_sys as opus;

use super::mp4::{self, Track};
use crate::soundtrack::{Frame, RATE};

/// Clear enough for voices with music.
const BITS_PER_SECOND: i32 = 96_000;

/// How many frames are compressed together: 20 milliseconds.
const PACKET: usize = RATE as usize / 50;

/// The recommended space for a packet.
const PACKET_SIZE: usize = 4000;

struct Encoder(NonNull<opus::OpusEncoder>);

/// Returns an M4A file.
pub fn to_m4a(sound: &[Frame]) -> Result<Vec<u8>> {
    let encoder = Encoder::new()?;
    let delay = encoder.delay()?;
    // The sound comes out of the encoder a little later than it goes in.
    let count = (sound.len() + usize::from(delay)).div_ceil(PACKET);
    let packets = (0..count)
        .map(|index| {
            let mut frames = [Frame::default(); PACKET];
            let rest = sound.get(index * PACKET..).unwrap_or_default();
            let length = rest.len().min(PACKET);
            frames[..length].copy_from_slice(&rest[..length]);
            encoder.encode(&frames)
        })
        .collect::<Result<Vec<_>>>()?;
    mp4::file(&Track {
        rate: RATE,
        frames: sound.len().try_into()?,
        delay,
        packet: PACKET as u32,
        packets: &packets,
    })
}

impl Encoder {
    fn new() -> Result<Self> {
        let mut result = opus::OPUS_OK;
        let encoder = unsafe {
            opus::opus_encoder_create(RATE as i32, 2, opus::OPUS_APPLICATION_AUDIO, &mut result)
        };
        check(result)?;
        let encoder = Self(NonNull::new(encoder).context("there is no encoder")?);
        check(unsafe {
            opus::opus_encoder_ctl(
                encoder.0.as_ptr(),
                opus::OPUS_SET_BITRATE_REQUEST,
                BITS_PER_SECOND,
            )
        })?;
        Ok(encoder)
    }

    /// How many frames at the start do not belong to the sound.
    fn delay(&self) -> Result<u16> {
        let mut delay = 0i32;
        check(unsafe {
            opus::opus_encoder_ctl(
                self.0.as_ptr(),
                opus::OPUS_GET_LOOKAHEAD_REQUEST,
                &raw mut delay,
            )
        })?;
        Ok(delay.try_into()?)
    }

    fn encode(&self, frames: &[Frame; PACKET]) -> Result<Vec<u8>> {
        let mut packet = vec![0; PACKET_SIZE];
        let length = unsafe {
            opus::opus_encode(
                self.0.as_ptr(),
                frames.as_flattened().as_ptr(),
                PACKET as i32,
                packet.as_mut_ptr(),
                PACKET_SIZE as i32,
            )
        };
        check(length)?;
        packet.truncate(length.try_into()?);
        Ok(packet)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { opus::opus_encoder_destroy(self.0.as_ptr()) };
    }
}

/// Negative numbers are errors.
fn check(result: i32) -> Result<()> {
    ensure!(result >= 0, "{}", unsafe {
        CStr::from_ptr(opus::opus_strerror(result)).to_string_lossy()
    });
    Ok(())
}
