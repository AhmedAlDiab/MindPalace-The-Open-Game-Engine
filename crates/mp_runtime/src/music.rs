//! Game-thread music streaming for [`GameApp`](crate::GameApp).
//!
//! [`MusicStream`] decodes OGG/Vorbis packets and pushes 48 kHz stereo frames
//! into a lock-free ring the audio callback drains. All decoding happens here,
//! on the game thread, so the callback never allocates and the engine's
//! allocation-free hot path is unaffected: nothing pumps unless a game asks.

use mp_audio::{MusicStream, OggError};

/// Frames pushed into the ring per [`MusicStage::pump`] call.
///
/// 1,024 frames is ~21 ms at 48 kHz, four callbacks' worth on a 256-frame
/// buffer, which keeps the ring ahead of the device without decoding the whole
/// track at once.
pub const DEFAULT_PUMP_BUDGET: usize = 1_024;

/// Ceiling for one automatic [`MusicStage::pump`] call.
///
/// A long frame (30 fps, or a hitch) may need more than the default budget;
/// 4,096 frames is ~85 ms, enough to refill a starved ring without decoding a
/// whole track in one tick.
pub const MAX_PUMP_BUDGET: usize = 4_096;

/// A music streaming failure.
#[derive(Debug)]
pub enum MusicError {
    /// No [`AudioHandle`](mp_audio::AudioHandle) is installed on this app.
    NoAudioHandle,
    /// The music ring already has an owner.
    AlreadyStreaming,
    /// The track could not be decoded.
    Decode(OggError),
    /// Control variant.
    Control(mp_audio::AudioError),
}

impl std::fmt::Display for MusicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAudioHandle => f.write_str("no audio handle is installed"),
            Self::AlreadyStreaming => f.write_str("a music stream is already open"),
            Self::Control(error) => write!(f, "{error}"),
            Self::Decode(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for MusicError {}

impl From<OggError> for MusicError {
    fn from(error: OggError) -> Self {
        Self::Decode(error)
    }
}

/// The active stream plus its per-call budget and last failure.
pub struct MusicStage {
    stream: MusicStream,
    budget: usize,
    last_error: Option<MusicError>,
    errored: bool,
}

impl std::fmt::Debug for MusicStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MusicStage")
            .field("stream", &self.stream)
            .field("budget", &self.budget)
            .field("last_error", &self.last_error)
            .field("errored", &self.errored)
            .finish()
    }
}

impl MusicStage {
    /// Wraps an open stream with the default budget.
    pub fn new(stream: MusicStream) -> Self {
        Self {
            stream,
            budget: DEFAULT_PUMP_BUDGET,
            last_error: None,
            errored: false,
        }
    }

    /// Records a pump failure once and stops retrying the broken stream.
    ///
    /// The error is logged exactly once so a decoding bug cannot spam the log
    /// every tick, and stays readable through [`MusicStage::last_error`].
    pub fn record_error(&mut self, error: MusicError) {
        if self.last_error.is_none() {
            eprintln!("mp: music stream failed: {error}");
        }
        self.last_error = Some(error);
        self.errored = true;
    }

    /// The last recorded failure, if this stream errored.
    pub fn last_error(&self) -> Option<&MusicError> {
        self.last_error.as_ref()
    }

    /// Whether a pump failure stopped this stream.
    pub fn has_error(&self) -> bool {
        self.errored
    }

    /// Changes how many frames one [`pump`](Self::pump) may decode.
    pub fn set_budget(&mut self, frames: usize) {
        self.budget = frames.max(64);
    }

    /// Decodes up to the budget into the ring; returns frames pushed.
    pub fn pump(&mut self) -> Result<usize, MusicError> {
        Ok(self.stream.pump(self.budget)?)
    }

    /// Seek deterministically to `seconds` from the start of the active track.
    pub fn seek_seconds(&mut self, seconds: f32) -> bool {
        if self.errored {
            return false;
        }
        self.stream.seek_seconds(seconds)
    }

    /// Enable or disable seamless looping on the active music stream.
    pub fn set_looping(&mut self, looping: bool) {
        self.stream.set_looping(looping);
    }

    /// Return whether the active music stream loops at EOF.
    pub fn is_looping(&self) -> bool {
        self.stream.is_looping()
    }

    /// Whether the decoder reached end of stream or a failure stopped it.
    pub fn is_finished(&self) -> bool {
        self.errored || self.stream.is_finished()
    }

    /// Total frames handed to the ring since the track opened.
    pub fn pushed_frames(&self) -> u64 {
        self.stream.pushed_frames()
    }

    /// The underlying stream, for advanced use.
    pub fn stream(&self) -> &MusicStream {
        &self.stream
    }

    /// Consumes the stage and hands back the decoder.
    pub fn into_stream(self) -> MusicStream {
        self.stream
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GameApp;
    use std::sync::Arc;

    /// The committed 0.5 s 440 Hz stereo fixture.
    const TONE: &[u8] = include_bytes!("../../mp_audio/tests/fixtures/tone.ogg");

    fn app_with_audio() -> GameApp {
        let scene = mp_schema::Scene {
            version: 1,
            name: "music".into(),
            demo_motion: false,
            canvas: mp_schema::Canvas {
                width: 200,
                height: 200,
                background: [0.0; 4],
            },
            root_entities: Vec::new(),
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
        };
        let mut app = GameApp::from_scene(scene, 7).expect("app builds");
        app.set_audio(mp_audio::AudioHandle::null(Arc::new(
            mp_audio::ClipBank::new(),
        )));
        app
    }

    #[test]
    fn open_pump_stop_reopen_pump_restarts_cleanly() {
        let mut app = app_with_audio();
        app.open_music_stream(TONE.to_vec()).expect("first open");
        assert!(app.pump_music().unwrap() > 0, "first track decodes");

        app.stop_music().unwrap();
        assert_eq!(
            app.pump_music().unwrap(),
            0,
            "a stopped stream pumps nothing"
        );

        app.open_music_stream(TONE.to_vec())
            .expect("re-open after stop must not return AlreadyStreaming");
        assert!(app.pump_music().unwrap() > 0, "second track decodes");
        app.stop_music().unwrap();
        app.stop_music().unwrap();
    }

    #[test]
    fn a_failed_open_keeps_the_ring_for_the_next_track() {
        let mut app = app_with_audio();
        assert!(app.open_music_stream(b"not-ogg".to_vec()).is_err());
        app.open_music_stream(TONE.to_vec())
            .expect("the failed open must not consume the stream feed");
        assert!(app.pump_music().unwrap() > 0, "the retry decodes frames");
        assert!(app.music_error().is_none());
        app.stop_music().unwrap();
    }

    #[test]
    fn full_command_queue_preserves_decode_error_and_allows_track_switch() {
        let mut app = app_with_audio();
        for _ in 0..mp_audio::COMMAND_CAPACITY {
            app.audio.as_mut().unwrap().stop_all().unwrap();
        }
        let error = app.open_music_stream(b"not-ogg".to_vec()).unwrap_err();
        assert!(matches!(error, MusicError::Decode(OggError::Decode(_))));
        app.open_music_stream(TONE.to_vec()).unwrap();
        assert!(app.pump_music().unwrap() > 0);
        app.stop_music().expect("returning the feed is non-fatal");
        app.open_music_stream(TONE.to_vec()).unwrap();
        assert!(app.pump_music().unwrap() > 0);
        let mut output = [0.0; 128];
        assert!(app.audio.as_mut().unwrap().render_null(&mut output));
        assert!(output.iter().any(|sample| *sample != 0.0));
    }

    #[test]
    fn a_recorded_error_is_logged_once_and_readable() {
        let (feed, _consumer) = rtrb::RingBuffer::new(64);
        let mut stage = MusicStage::new(MusicStream::open_ogg(TONE.to_vec(), feed).unwrap());
        assert!(stage.last_error().is_none());
        assert!(!stage.has_error());
        stage.record_error(MusicError::NoAudioHandle);
        assert!(stage.has_error());
        assert!(stage.is_finished(), "a broken stream stops pumping");
        assert_eq!(
            stage.last_error().map(ToString::to_string).as_deref(),
            Some("no audio handle is installed")
        );
    }

    #[test]
    fn errors_are_descriptive() {
        assert_eq!(
            MusicError::NoAudioHandle.to_string(),
            "no audio handle is installed"
        );
        assert!(!MusicError::AlreadyStreaming.to_string().is_empty());
    }

    #[test]
    fn stage_reports_progress_and_finishes() {
        // The tone is 23,552 frames, so the ring must be bigger than the track
        // for a test that never drains it — otherwise `pump` correctly stalls
        // on a full ring and the loop would never finish.
        let (feed, _consumer) = rtrb::RingBuffer::new(32_768);
        let mut stage = MusicStage::new(MusicStream::open_ogg(TONE.to_vec(), feed).unwrap());
        stage.set_budget(4_096);
        let mut pumped = 0;
        for _ in 0..64 {
            if stage.is_finished() {
                break;
            }
            pumped += stage.pump().unwrap();
        }
        assert!(stage.is_finished(), "stream should reach end of track");
        assert_eq!(pumped, 23_552, "every frame is pushed exactly once");
        assert_eq!(stage.pushed_frames(), pumped as u64);
        assert_eq!(stage.stream().source_rate(), 48_000);
    }

    #[test]
    fn a_full_ring_makes_pump_stall_without_losing_frames() {
        // Ring smaller than the track: `pump` must report 0, never drop.
        let (feed, mut consumer) = rtrb::RingBuffer::new(64);
        let mut stage = MusicStage::new(MusicStream::open_ogg(TONE.to_vec(), feed).unwrap());
        assert_eq!(stage.pump().unwrap(), 64);
        assert_eq!(stage.pump().unwrap(), 0, "ring is full");
        assert!(!stage.is_finished());
        let first = consumer.pop().unwrap();
        assert_ne!(first.left, 0.0);
        assert_eq!(stage.pump().unwrap(), 1, "one slot frees one frame");
    }

    #[test]
    fn seek_seconds_advances_rewinds_clamps_and_guards_non_finite() {
        let mut app = app_with_audio();
        app.open_music_stream(TONE.to_vec()).unwrap();
        assert!(!app.seek_music(f32::NAN));
        assert!(!app.seek_music(f32::INFINITY));

        assert!(app.seek_music(0.25));
        let (feed, _consumer) = rtrb::RingBuffer::new(32_768);
        let mut stream = MusicStream::open_ogg(TONE.to_vec(), feed).unwrap();
        assert!(!stream.seek_seconds(f32::NAN));
        assert!(stream.seek_seconds(0.25));
        let mut mid_frames = 0usize;
        for _ in 0..64 {
            if stream.is_finished() {
                break;
            }
            mid_frames += stream.pump(4_096).unwrap();
        }
        assert!(
            mid_frames > 0 && mid_frames < 23_552,
            "mid_frames={mid_frames}"
        );

        let (feed2, _consumer2) = rtrb::RingBuffer::new(32_768);
        let mut stream2 = MusicStream::open_ogg(TONE.to_vec(), feed2).unwrap();
        assert!(stream2.seek_seconds(0.25));
        let mut mid_frames2 = 0usize;
        for _ in 0..64 {
            if stream2.is_finished() {
                break;
            }
            mid_frames2 += stream2.pump(4_096).unwrap();
        }
        assert_eq!(mid_frames, mid_frames2, "seek must be deterministic");

        assert!(stream.seek_seconds(-5.0));
        assert!(!stream.is_finished());
        assert!(stream.seek_seconds(99.0));
        assert!(stream.is_finished());
    }

    #[test]
    fn open_music_stream_accepts_wav_looping_and_seeking() {
        let samples = vec![0.25_f32; 480 * 2];
        let clip = mp_audio::Clip::from_boxed(samples.into_boxed_slice()).unwrap();
        let wav = mp_audio::wav_encode::encode_wav_pcm16(&clip);
        let mut app = app_with_audio();
        app.open_music_stream(wav).expect("WAV music stream opens");
        assert!(app.set_music_looping(true));
        assert!(app.music_mut().unwrap().is_looping());
        assert!(app.seek_music(0.002));
        assert!(app.pump_music().unwrap() > 0);
        app.stop_music().unwrap();
    }
}
