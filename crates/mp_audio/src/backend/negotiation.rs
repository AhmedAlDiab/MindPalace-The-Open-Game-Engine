use crate::{AudioError, CHANNELS};

pub(super) const AAUDIO_FORMAT_PCM_FLOAT: i32 = 2;

pub(super) fn negotiate<T>(
    mut open: impl FnMut(bool) -> Result<(T, i32, i32, i32), AudioError>,
    mut close: impl FnMut(T),
) -> Result<(T, u32), AudioError> {
    let mut attempt = |exclusive| {
        let (stream, format, channels, rate) = open(exclusive)?;
        if format == AAUDIO_FORMAT_PCM_FLOAT && channels == CHANNELS as i32 && rate > 0 {
            Ok((stream, rate as u32))
        } else {
            close(stream);
            Err(AudioError::Backend(format!(
                "unsupported AAudio output: format={format}, channels={channels}, rate={rate}"
            )))
        }
    };
    attempt(true).or_else(|_| attempt(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_float_stereo_streams() {
        for (fmt, channels, rate) in [
            (1, 2, 48000),
            (2, 1, 48000),
            (2, 6, 48000),
            (2, 2, 0),
            (2, 2, -1),
        ] {
            assert!(negotiate(|_| Ok(((), fmt, channels, rate)), |_| {}).is_err());
        }
        assert_eq!(
            negotiate(|_| Ok(((), 2, 2, 44100)), |_| panic!())
                .unwrap()
                .1,
            44100
        );
    }
    #[test]
    fn invalid_exclusive_stream_retries_shared() {
        let mut closed = Vec::new();
        let result = negotiate(
            |exclusive| Ok((exclusive, 2, if exclusive { 1 } else { 2 }, 48000)),
            |s| closed.push(s),
        );
        assert_eq!(closed, [true]);
        assert_eq!(result.unwrap(), (false, 48000));
    }
    #[test]
    fn invalid_shared_stream_never_starts() {
        let mut closed = Vec::new();
        let result = negotiate(|exclusive| Ok((exclusive, 1, 2, 48000)), |s| closed.push(s));
        assert!(matches!(result, Err(AudioError::Backend(_))));
        assert_eq!(closed, [true, false]);
    }
}
