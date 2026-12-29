//! Lightweight Web Audio bridge fed from the null mixer produced by `mp_runtime`.

use std::rc::Rc;

use wasm_bindgen::prelude::*;

use crate::error::WebError;

/// Maximum rendered frames per pump call: 0.1 s at 48 kHz.
const MAX_FRAMES_PER_CALL: usize = 4_800;

#[wasm_bindgen(inline_js = r#"
export class WebAudioBridge {
    constructor() {
        this.context = null;
        this.nextTime = 0;
        this.unlocked = false;
        this.available = typeof globalThis !== "undefined"
            && typeof (globalThis.AudioContext || globalThis.webkitAudioContext) === "function";
    }
    unlock() {
        if (!this.available) {
            return false;
        }
        if (this.unlocked && this.context !== null && this.context.state === "running") {
            return true;
        }
        this.unlocked = false;
        const Ctor = globalThis.AudioContext || globalThis.webkitAudioContext;
        if (!Ctor) {
            this.available = false;
            return false;
        }
        try {
            if (this.context === null || this.context.state === "closed") {
                this.context = new Ctor();
                this.nextTime = 0;
            }
            const ctx = this.context;
            if (ctx.state === "running") {
                this.unlocked = true;
                return true;
            }
            if (typeof ctx.resume === "function") {
                const self = this;
                const pending = ctx.resume();
                if (pending && typeof pending.then === "function") {
                    pending.then(
                        function () {
                            if (self.context === ctx && ctx.state === "running") {
                                self.unlocked = true;
                            }
                        },
                        function () {
                            if (self.context === ctx) {
                                self.unlocked = false;
                            }
                        }
                    );
                }
            }
            return this.unlocked;
        } catch (_error) {
            this.unlocked = false;
            return false;
        }
    }
    pushStereo(samples, sample_rate) {
        try {
            const ctx = this.context;
            if (!this.available || ctx === null || ctx.state !== "running") {
                return false;
            }
            if (!(samples instanceof Float32Array)
                || !(sample_rate >= 8000 && sample_rate <= 96000)) {
                return false;
            }
            const frames = Math.floor(samples.length / 2);
            if (frames <= 0) {
                return false;
            }
            const now = ctx.currentTime;
            const lead = 0.5;
            if (!Number.isFinite(this.nextTime)
                || this.nextTime < now
                || this.nextTime > now + lead) {
                this.nextTime = now;
            }
            const start = this.nextTime;
            const buffer = ctx.createBuffer(2, frames, sample_rate);
            const left = buffer.getChannelData(0);
            const right = buffer.getChannelData(1);
            for (let i = 0; i < frames; i += 1) {
                left[i] = samples[i * 2];
                right[i] = samples[i * 2 + 1];
            }
            const source = ctx.createBufferSource();
            source.buffer = buffer;
            source.connect(ctx.destination);
            source.start(start);
            this.nextTime = start + frames / sample_rate;
            return true;
        } catch (_error) {
            return false;
        }
    }
    close() {
        try {
            const ctx = this.context;
            if (ctx !== null && typeof ctx.close === "function") {
                const pending = ctx.close();
                if (pending && typeof pending.catch === "function") {
                    pending.catch(function () {});
                }
            }
        } catch (_error) {
            // Closing the context is best effort.
        }
        this.context = null;
        this.nextTime = 0;
        this.unlocked = false;
    }
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = WebAudioBridge)]
    pub(crate) type WebAudioBridge;

    #[wasm_bindgen(constructor, js_class = "WebAudioBridge")]
    pub(crate) fn new() -> WebAudioBridge;

    #[wasm_bindgen(method, js_class = "WebAudioBridge")]
    pub(crate) fn unlock(this: &WebAudioBridge) -> bool;

    #[wasm_bindgen(method, js_class = "WebAudioBridge", js_name = pushStereo)]
    pub(crate) fn push_stereo(this: &WebAudioBridge, samples: &[f32], sample_rate: u32) -> bool;

    #[wasm_bindgen(method, js_class = "WebAudioBridge")]
    pub(crate) fn close(this: &WebAudioBridge);
}

/// Construct the Web Audio bridge; failure to reach Web Audio is deferred to
/// `unlock`/`pushStereo`, which become no-ops.
pub(crate) fn create_bridge() -> Result<Rc<WebAudioBridge>, WebError> {
    Ok(Rc::new(WebAudioBridge::new()))
}

/// Render at most 0.1 s of 48 kHz stereo audio from the app's null mixer and
/// schedule it on the bridge only when `render_null` produced samples.
pub(crate) fn pump_audio(
    app: &mut mp_runtime::GameApp,
    bridge: &WebAudioBridge,
    elapsed_secs: f64,
    scratch: &mut Vec<f32>,
) {
    if !elapsed_secs.is_finite() || elapsed_secs <= 0.0 {
        return;
    }
    let rate = mp_audio::DEFAULT_SAMPLE_RATE;
    let clamped = elapsed_secs.min(0.1);
    let frames = ((clamped * f64::from(rate)) as usize).min(MAX_FRAMES_PER_CALL);
    if frames == 0 {
        return;
    }
    let Some(audio) = app.audio_mut() else {
        return;
    };
    let samples = frames * 2;
    scratch.resize(samples, 0.0);
    let buffer = scratch.as_mut_slice();
    if !audio.render_null(buffer) {
        return;
    }
    let _ = bridge.push_stereo(buffer, rate);
    scratch.clear();
}
