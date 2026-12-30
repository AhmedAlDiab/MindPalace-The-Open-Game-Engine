//! Stream tests, kept in their own file to keep `stream.rs` small.

use super::*;

use crate::ogg::decode_ogg;
use rtrb::RingBuffer;

const TONE: &[u8] = include_bytes!("../tests/fixtures/tone.ogg");

fn pair(capacity: usize) -> (StreamFeed, StreamSink) {
    let (producer, consumer) = RingBuffer::new(capacity);
    (producer.into(), StreamSink::new(consumer, 1.0))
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

#[test]
fn partially_consumed_stream_stop_preserves_new_frames() {
    let (mut feed, mut sink) = pair(4);
    for _ in 0..3 {
        feed.push(StereoFrame::new(0.1, 0.)).unwrap();
    }
    sink.next_frame();
    let first = feed.published;
    feed.push(StereoFrame::new(0.2, 0.)).unwrap();
    let second = feed.published;
    feed.push(StereoFrame::new(0.3, 0.)).unwrap();
    assert!(feed.push(StereoFrame::SILENCE).is_err());
    assert_eq!(feed.published, 5);
    sink.discard_through.store(second, Ordering::Release);
    sink.discard(first);
    assert_eq!(sink.next_frame().left, 0.3);
    sink.discard(second);
    assert_eq!(sink.underruns(), 0);
}
#[test]
fn same_tick_track_switch_discards_only_old_tail() {
    use crate::{AudioHandle, ClipBank};
    for full in [false, true] {
        let mut h = AudioHandle::null(ClipBank::new().into_shared());
        let mut old = h.take_stream_feed().unwrap();
        old.push(StereoFrame::new(-0.5, -0.5)).unwrap();
        if full {
            for _ in 0..crate::COMMAND_CAPACITY {
                h.stop_all().unwrap();
            }
        }
        h.return_stream_feed(old);
        let mut next = h.take_stream_feed().unwrap();
        next.push(StereoFrame::new(0.5, 0.5)).unwrap();
        let mut out = [0.; 2];
        assert!(h.render_null(&mut out));
        assert!(out[0] > 0. && out[1] > 0.);
    }
}

#[test]
fn callback_keeps_one_boundary_and_standalone_pull_refreshes_it() {
    let (mut feed, mut sink) = pair(8);
    for value in [0.1, 0.2, 0.3, 0.4] {
        feed.push(StereoFrame::new(value, value)).unwrap();
    }
    sink.snapshot_discard_boundary();
    sink.discard_through.store(2, Ordering::Release);
    assert_eq!(sink.next_frame_in_callback().left, 0.1);
    let mut output = [StereoFrame::SILENCE];
    assert_eq!(sink.pull(&mut output), 1);
    assert_eq!(output[0].left, 0.3);
    assert_eq!(sink.next_frame().left, 0.4);
}

#[test]
fn sink_sanitizes_non_finite_frames_on_pull_and_next_frame() {
    let (mut feed, mut sink) = pair(8);
    feed.push(StereoFrame::new(f32::NAN, f32::INFINITY))
        .unwrap();
    feed.push(StereoFrame::new(f32::NEG_INFINITY, f32::NAN))
        .unwrap();
    sink.set_gain(0.0);
    assert_eq!(sink.next_frame(), StereoFrame::SILENCE);
    let mut out = [StereoFrame::new(1.0, 1.0)];
    assert_eq!(sink.pull(&mut out), 1);
    assert_eq!(out[0], StereoFrame::SILENCE);
}

#[test]
fn music_stream_resamples_to_feed_device_sample_rate() {
    let expected_48k = decode_ogg(TONE).unwrap().len() / 2;
    let mut reader_44k = VorbisReader::with_output_rate(TONE.to_vec(), 44_100).unwrap();
    assert_eq!(reader_44k.output_rate(), 44_100);
    let mut out_44k = Vec::new();
    while reader_44k.read_packet(&mut out_44k).unwrap() > 0 {}

    let (producer, consumer) = rtrb::RingBuffer::new(128);
    let mut sink = StreamSink::new(consumer, 1.0);
    let feed = StreamFeed::with_sample_rate(producer, 44_100);
    let mut stream = MusicStream::open_ogg_checked(TONE.to_vec(), feed).unwrap();
    assert_eq!(stream.output_rate(), 44_100);
    let mut streamed = 0usize;
    let mut scratch = [StereoFrame::SILENCE; 128];
    loop {
        stream.pump(128).unwrap();
        let pulled = sink.pull(&mut scratch);
        streamed += pulled;
        if pulled == 0 && stream.is_finished() {
            break;
        }
    }

    let expected_44k = (expected_48k as f64 * 44_100.0 / 48_000.0).round() as isize;
    assert_eq!(streamed, out_44k.len());
    assert!(
        (streamed as isize - expected_44k).abs() <= 4,
        "44.1 kHz stream yielded {streamed} frames, expected ~{expected_44k} (48k={expected_48k})"
    );
}

#[test]
fn wav_music_stream_decodes_loops_and_seeks_deterministically() {
    let samples: Vec<f32> = (0..480)
        .flat_map(|i| {
            let v = if i < 240 { 0.25 } else { -0.25 };
            [v, v]
        })
        .collect();
    let clip = crate::Clip::from_boxed(samples.into_boxed_slice()).unwrap();
    let wav = crate::wav_encode::encode_wav_pcm16(&clip);

    let (feed, mut sink) = pair(2048);
    let mut stream = MusicStream::from_bytes(wav.clone(), feed).unwrap();
    assert_eq!(stream.source_rate(), 48_000);
    assert_eq!(stream.output_rate(), 48_000);
    assert_eq!(stream.pump(1024).unwrap(), 480);
    assert!(stream.is_finished());

    // Seek to 0.005s (240 frames) -> negative half.
    assert!(stream.seek_seconds(0.005));
    assert!(!stream.is_finished());
    let mut discard = [StereoFrame::SILENCE; 480];
    let _ = sink.pull(&mut discard);
    assert_eq!(stream.pump(1024).unwrap(), 240);
    let first = sink.next_frame();
    assert!(first.left < -0.1, "expected negative half, got {first:?}");

    // Looping wraps past EOF cleanly.
    stream.set_looping(true);
    assert!(stream.is_looping());
    assert!(stream.seek_seconds(0.0));
    assert_eq!(stream.pump(1000).unwrap(), 1000);
    assert!(!stream.is_finished());
}
