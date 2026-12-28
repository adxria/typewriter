//! Compresses sound with Windows. Not every Windows can do that: some editions come
//! without media features, so this must not become necessary for the app to start.

use anyhow::{Result, ensure};
use windows::{
    Media::{
        MediaProperties::{AudioEncodingQuality, MediaEncodingProfile},
        Transcoding::MediaTranscoder,
    },
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
};

use crate::soundtrack::{Frame, RATE};

/// Clear enough for voices with music.
const BITS_PER_SECOND: u32 = 96_000;

/// Returns an M4A file.
pub fn to_m4a(sound: &[Frame]) -> Result<Vec<u8>> {
    let input = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&input)?;
    writer.WriteBytes(&to_wave(sound))?;
    writer.StoreAsync()?.join()?;
    input.Seek(0)?;

    let profile = MediaEncodingProfile::CreateM4a(AudioEncodingQuality::Medium)?;
    let format = profile.Audio()?;
    format.SetSampleRate(RATE)?;
    format.SetBitrate(BITS_PER_SECOND)?;
    let output = InMemoryRandomAccessStream::new()?;
    let transcoder = MediaTranscoder::new()?;
    let work = transcoder
        .PrepareStreamTranscodeAsync(&input, &output, &profile)?
        .join()?;
    ensure!(work.CanTranscode()?, "{:?}", work.FailureReason()?);
    work.TranscodeAsync()?.join()?;

    let size = u32::try_from(output.Size()?)?;
    let reader = DataReader::CreateDataReader(&output.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut file = vec![0; size as usize];
    reader.ReadBytes(&mut file)?;
    Ok(file)
}

fn to_wave(sound: &[Frame]) -> Vec<u8> {
    let frame = size_of::<Frame>() as u32;
    let size = size_of_val(sound) as u32;
    let mut file = Vec::with_capacity(44 + size as usize);
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * frame).to_le_bytes());
    file.extend((frame as u16).to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(sound.iter().flatten().flat_map(|side| side.to_le_bytes()));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_small_files() {
        let wave = |index: usize| ((index as f32 * 0.06).sin() * 8000.0) as i16;
        let sound: Vec<Frame> = (0..RATE as usize * 2)
            .map(|index| [wave(index); 2])
            .collect();
        let file = to_m4a(&sound).unwrap();
        assert_eq!(&file[4..8], b"ftyp");
        // Two seconds.
        assert!((10_000..40_000).contains(&file.len()), "{}", file.len());
    }
}
