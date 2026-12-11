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
