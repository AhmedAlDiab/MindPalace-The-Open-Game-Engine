//! Stream tests, kept in their own file to keep `stream.rs` small.

use super::*;

use crate::ogg::decode_ogg;
use rtrb::RingBuffer;

const TONE: &[u8] = include_bytes!("../tests/fixtures/tone.ogg");

fn pair(capacity: usize) -> (Producer<StereoFrame>, StreamSink) {
    let (producer, consumer) = RingBuffer::new(capacity);
    (producer, StreamSink::new(consumer, 1.0))
}

#[test]
fn a_full_ring_resumes_mid_packet_without_dropping_samples() {
    let expected = decode_ogg(TONE).unwrap();
    let total_frames = expected.len() / 2;
    // A 64-frame ring with a 64-frame budget would lose the rest of every
    // packet without the cursor.
    let (producer, mut sink) = pair(64);
    let mut stream = MusicStream::open_ogg(TONE.to_vec(), producer).unwrap();

    let mut collected: Vec<StereoFrame> = Vec::with_capacity(total_frames);
    let mut scratch = [StereoFrame::SILENCE; 64];
    while collected.len() < total_frames {
        stream.pump(64).unwrap();
        let pulled = sink.pull(&mut scratch);
        collected.extend_from_slice(&scratch[..pulled]);
        // Simulate a callback that consumed exactly what the game pushed.
        if pulled == 0 && stream.is_finished() {
            break;
        }
    }
    assert_eq!(collected.len(), total_frames, "no sample may be dropped");
    for (index, frame) in collected.iter().enumerate() {
        assert_eq!(frame.left, expected[index * 2], "frame {index}");
        assert_eq!(frame.right, expected[index * 2 + 1], "frame {index}");
    }
    while stream.pump(64).unwrap() > 0 {}
    assert!(stream.is_finished());
}

#[test]
fn oversized_budgets_stop_at_the_ring_capacity() {
    let (producer, _sink) = pair(128);
    let mut stream = MusicStream::open_ogg(TONE.to_vec(), producer).unwrap();
    assert_eq!(stream.pump(10_000).unwrap(), 128);
    assert_eq!(stream.free_slots(), 0);
    assert_eq!(stream.pump(10).unwrap(), 0, "ring is full");
    assert_eq!(stream.source_rate(), 48_000);
}

#[test]
fn a_failed_open_hands_the_feed_back_for_a_retry() {
    let (producer, _sink) = pair(128);
    let (error, feed) = MusicStream::open_ogg_checked(b"not-ogg".to_vec(), producer)
        .expect_err("garbage must not open");
    assert!(matches!(error, OggError::Decode(_)), "{error:?}");
    let mut stream = MusicStream::open_ogg_checked(TONE.to_vec(), feed)
        .expect("the same ring opens a real track");
    assert!(stream.pump(64).unwrap() > 0, "the retry pumps frames");
}

#[test]
fn sink_reports_underruns_and_silence() {
    let (mut producer, mut sink) = pair(8);
    assert!(sink.buffered() == 0);
    assert_eq!(sink.next_frame(), StereoFrame::SILENCE);
    assert_eq!(sink.underruns(), 1);
    producer.push(StereoFrame::new(0.5, 0.25)).unwrap();
    assert_eq!(sink.buffered(), 1);
    assert_eq!(sink.next_frame(), StereoFrame::new(0.5, 0.25));
    sink.set_gain(0.5);
    producer.push(StereoFrame::new(0.5, 0.25)).unwrap();
    assert_eq!(sink.next_frame(), StereoFrame::new(0.25, 0.125));
}

#[test]
fn pull_fills_trailing_frames_with_silence() {
    let (mut producer, mut sink) = pair(8);
    producer.push(StereoFrame::new(1.0, -1.0)).unwrap();
    let mut out = [StereoFrame::new(9.0, 9.0); 3];
    assert_eq!(sink.pull(&mut out), 1);
    assert_eq!(out[0], StereoFrame::new(1.0, -1.0));
    assert_eq!(out[1], StereoFrame::SILENCE);
    assert_eq!(out[2], StereoFrame::SILENCE);
    assert_eq!(sink.underruns(), 2);
}
