//! OGG/Vorbis decode behaviour, exercised through the public `mp_audio` API.
//!
//! These live outside `src/ogg.rs` so the decoder source stays small; the module
//! also has to prove that the one-pass interleaved path is sample-identical to
//! the `StereoFrame` path it replaced.

use mp_audio::{OggError, VorbisReader, decode_ogg, decode_ogg_clip};

/// The committed fixture is a 0.5 s 440 Hz sine, encoded by ffmpeg.
const TONE: &[u8] = include_bytes!("fixtures/tone.ogg");

#[test]
fn fixture_decodes_to_half_a_second_of_stereo() {
    let samples = decode_ogg(TONE).expect("tone.ogg decodes");
    let frames = samples.len() / 2;
    // ffmpeg and lewton both decode 23,552 frames: the first Vorbis
    // packet is a priming packet with no output.
    assert!(
        (23_400..=23_700).contains(&frames),
        "expected ~23.5k frames at 48 kHz, got {frames}"
    );
    let peak = samples.iter().fold(0.0_f32, |acc, s| acc.max(s.abs()));
    assert!(peak > 0.4, "tone should be loud, peak {peak}");
    // A mono source is duplicated, so both channels must match exactly.
    for pair in samples.as_chunks::<2>().0 {
        assert_eq!(pair[0], pair[1]);
    }
}

#[test]
fn fixture_reports_its_source_format() {
    let reader = VorbisReader::new(TONE.to_vec()).expect("tone.ogg opens");
    assert_eq!(reader.source_rate(), 48_000);
    assert_eq!(reader.channels(), 2);
    assert!(!reader.is_finished());
}

#[test]
fn empty_and_corrupt_inputs_are_reported() {
    assert!(matches!(decode_ogg(&[]), Err(OggError::Empty)));
    let garbage = vec![0x4f, 0x67, 0x67, 0x53, 0, 0, 0, 0];
    assert!(matches!(
        decode_ogg_clip(&garbage),
        Err(OggError::Decode(_))
    ));
}

#[test]
fn reading_packets_concatenates_to_the_same_samples() {
    let expected = decode_ogg(TONE).unwrap();
    let mut reader = VorbisReader::new(TONE.to_vec()).unwrap();
    let mut frames = Vec::new();
    let mut packets = 0;
    loop {
        let written = reader.read_packet(&mut frames).unwrap();
        if written == 0 {
            break;
        }
        packets += 1;
        assert!(written <= VorbisReader::max_packet_frames());
    }
    assert!(packets >= 2, "a 0.5 s tone spans several packets");
    assert_eq!(frames.len() * 2, expected.len());
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame.left, expected[index * 2]);
        assert_eq!(frame.right, expected[index * 2 + 1]);
    }
    assert!(reader.is_finished());
}

#[test]
fn one_pass_interleaved_decode_matches_the_frame_path() {
    // A 48 kHz stereo fixture takes the direct path; it must be
    // sample-identical to the StereoFrame path it replaced.
    let direct = decode_ogg(TONE).expect("direct decode");
    let mut reader = VorbisReader::new(TONE.to_vec()).unwrap();
    let mut frames = Vec::new();
    while reader.read_packet(&mut frames).unwrap() > 0 {}
    assert_eq!(direct.len(), frames.len() * 2);
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(direct[index * 2].to_bits(), frame.left.to_bits());
        assert_eq!(direct[index * 2 + 1].to_bits(), frame.right.to_bits());
    }
}

#[test]
fn decode_ogg_clip_shares_the_same_samples() {
    let clip = decode_ogg_clip(TONE).expect("tone.ogg becomes a clip");
    let samples = decode_ogg(TONE).unwrap();
    assert_eq!(clip.samples(), samples.as_slice());
}

fn ogg_crc32(page: &[u8]) -> u32 {
    let mut crc = 0u32;
    for (idx, &byte) in page.iter().enumerate() {
        // CRC field occupies bytes 22..26 and is zeroed during calculation.
        let b = if (22..26).contains(&idx) { 0 } else { byte };
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            if crc & 0x8000_0000 != 0 {
                crc = (crc << 1) ^ 0x04c1_1db7;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

fn stamp_ogg_crc(page: &mut [u8]) {
    let crc = ogg_crc32(page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
}

fn split_ogg_pages(mut bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut pages = Vec::new();
    while !bytes.is_empty() {
        assert_eq!(&bytes[..4], b"OggS");
        let n_seg = bytes[26] as usize;
        let body_len: usize = bytes[27..27 + n_seg].iter().map(|&s| s as usize).sum();
        let total = 27 + n_seg + body_len;
        pages.push(bytes[..total].to_vec());
        bytes = &bytes[total..];
    }
    pages
}

#[test]
fn zero_channel_vorbis_header_and_no_channels_error() {
    assert!(OggError::NoChannels.to_string().contains("no channels"));
    let mut pages = split_ogg_pages(TONE);
    let ident_page = &mut pages[0];
    let n_seg = ident_page[26] as usize;
    let body_start = 27 + n_seg;
    // Vorbis ident packet: [0x01, "vorbis"(6), version(4), audio_channels(1), ...]
    assert_eq!(&ident_page[body_start..body_start + 7], b"\x01vorbis");
    ident_page[body_start + 11] = 0;
    stamp_ogg_crc(ident_page);
    let mutated: Vec<u8> = pages.into_iter().flatten().collect();
    let err = VorbisReader::new(mutated).unwrap_err();
    assert!(
        matches!(err, OggError::NoChannels | OggError::Decode(_)),
        "expected NoChannels or Decode error for 0-channel header, got {err:?}"
    );
}

#[test]
fn stream_exceeding_max_clip_frames_returns_too_long() {
    let pages = split_ogg_pages(TONE);
    // Pages 0..=1 carry the Vorbis identification + comment/setup headers.
    let mut long_ogg = Vec::new();
    long_ogg.extend_from_slice(&pages[0]);
    long_ogg.extend_from_slice(&pages[1]);
    let audio_pages = &pages[2..];
    let last_granule = u64::from_le_bytes(audio_pages.last().unwrap()[6..14].try_into().unwrap());
    let mut seq = 2u32;
    let mut base_granule = 0u64;
    // Repeat the 0.5 s fixture 65 times (~32.5 s > 30 s MAX_CLIP_FRAMES).
    let repeats = 65usize;
    for r in 0..repeats {
        for (pi, orig) in audio_pages.iter().enumerate() {
            let mut page = orig.clone();
            let is_very_last = r + 1 == repeats && pi + 1 == audio_pages.len();
            if is_very_last {
                page[5] |= 0x04;
            } else {
                page[5] &= !0x04;
            }
            let g = u64::from_le_bytes(page[6..14].try_into().unwrap());
            let new_g = base_granule.saturating_add(g);
            page[6..14].copy_from_slice(&new_g.to_le_bytes());
            page[18..22].copy_from_slice(&seq.to_le_bytes());
            seq += 1;
            stamp_ogg_crc(&mut page);
            long_ogg.extend_from_slice(&page);
        }
        base_granule = base_granule.saturating_add(last_granule);
    }
    let err = decode_ogg(&long_ogg).unwrap_err();
    assert!(
        matches!(err, OggError::TooLong),
        "expected OggError::TooLong past MAX_CLIP_FRAMES, got {err:?}"
    );
}
