//! Integration guard for the callback's no-heap-allocation contract.

use mp_audio::{
    AudioBus, AudioCommand, COMMAND_CAPACITY, ClipBank, ComboLadderConfig, ComboPitchLadder,
    DEFAULT_SAMPLE_RATE, MixState, SynthNote, Waveform,
};
use rtrb::RingBuffer;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

// SAFETY: this wrapper delegates every operation to System with the original
// layout and only adds a relaxed atomic increment on allocation.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller upholds GlobalAlloc::alloc's layout contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: ptr and layout are forwarded unchanged from a matching
        // allocation, as required by GlobalAlloc::dealloc.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: all arguments are forwarded unchanged and meet realloc's
        // contract by virtue of the original caller.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn one_hundred_callbacks_do_not_allocate() {
    let mut bank = ClipBank::new();
    let clip = bank
        .add_samples(
            (0..DEFAULT_SAMPLE_RATE as usize * 2)
                .map(|index| if index % 2 == 0 { 0.5 } else { -0.5 })
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        )
        .unwrap();
    let (mut producer, consumer) = RingBuffer::new(COMMAND_CAPACITY);
    let mut state = MixState::new(consumer, Arc::new(bank), DEFAULT_SAMPLE_RATE);
    producer
        .push(AudioCommand::PlayMusic {
            clip,
            gain: 0.8,
            looping: true,
        })
        .unwrap();

    // Warm lazy CPU/library paths before taking the measurement. All buffers
    // used by the measured callbacks have fixed stack storage.
    let mut output = [0.0_f32; 256];
    let mut ladder = ComboPitchLadder::new(ComboLadderConfig::default());
    let note_tpl = SynthNote::new(Waveform::Triangle, 330.0, 0.08, 0.3);
    state.process_interleaved(&mut output);
    let before = ALLOCATIONS.load(Ordering::Relaxed);

    for callback in 0..100 {
        if let Some(note) = ladder.trigger_note(
            callback as f64 * 0.05,
            state.mixer().active_voices(),
            note_tpl,
        ) {
            let _ = producer.push(AudioCommand::PlayNote {
                note,
                bus: AudioBus::Sfx,
            });
        }
        if callback % 10 == 0 {
            producer
                .push(AudioCommand::SetClipGain {
                    clip,
                    gain: 0.25 + callback as f32 * 0.005,
                })
                .unwrap();
            // M7: pitched bus voices + bus gain/mute ramps in the same loop.
            producer
                .push(AudioCommand::PlayOnBus {
                    clip,
                    bus: AudioBus::Sfx,
                    gain: 0.5,
                    pitch: 1.0 + (callback % 5) as f32 * 0.1,
                    looping: false,
                })
                .unwrap();
            producer
                .push(AudioCommand::PlayNote {
                    note: SynthNote::new(
                        Waveform::Triangle,
                        330.0 + callback as f32 * 4.0,
                        0.08,
                        0.3,
                    ),
                    bus: AudioBus::Sfx,
                })
                .unwrap();
            if callback % 25 == 0 {
                producer
                    .push(AudioCommand::PlayNoteAt {
                        note: SynthNote::new(Waveform::Noise, 440.0, 0.03, 0.2),
                        bus: AudioBus::Sfx,
                        at_frame: state.clock().frames_rendered() + 64,
                    })
                    .unwrap();
            }
            if callback % 20 == 0 {
                producer
                    .push(AudioCommand::SetBusGain {
                        bus: AudioBus::Music,
                        gain: 0.9,
                    })
                    .unwrap();
            }
            if callback == 50 {
                producer
                    .push(AudioCommand::SetBusMuted {
                        bus: AudioBus::Music,
                        muted: true,
                    })
                    .unwrap();
            }
            if callback == 70 {
                producer
                    .push(AudioCommand::SetBusMuted {
                        bus: AudioBus::Music,
                        muted: false,
                    })
                    .unwrap();
            }
        }
        state.process_interleaved(&mut output);
    }

    let after = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(after, before, "audio callbacks allocated on the heap");
    assert!(output.iter().any(|sample| *sample != 0.0));
}
