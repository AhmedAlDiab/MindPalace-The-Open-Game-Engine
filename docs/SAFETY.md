# Safety & `unsafe` Inventory

Mindpalace isolates `unsafe` code to strictly scoped FFI, allocator-accounting, and Wasm C-runtime boundaries. No simulation, ECS, physics, UI, or rendering pipeline logic uses `unsafe` for performance tricks or unchecked aliasing.

## Workspace Policy

- **Safe-by-default engine crates:** `mp_core`, `mp_ecs`, `mp_mobile_kit`, `mp_physics_2d`, `mp_platform`, `mp_player`, `mp_player_host`, `mp_render`, `mp_render_2d`, `mp_render_3d`, `mp_runner`, `mp_runtime`, `mp_schema`, `mp_tools`, `mp_ui`, and `mp_web` contain zero production `unsafe` blocks (outside of `#[cfg(test)]` / `tests/` allocator harnesses and documentation comments).
- **Scoped exceptions only:** Production `unsafe` is permitted solely for:
  1. Platform C-ABI / JNI / Win32 FFI bindings.
  2. Real-time audio callback state handoff.
  3. Browser `wasm32-unknown-unknown` C/C++ allocator and zero-import WASI shims for embedded Luau.
  4. `#[global_allocator]` counting wrappers in unit and integration tests.
- **No `:line` drift:** Every entry below names the crate and module file only. Update this document whenever an `unsafe` boundary is added, moved, or removed.

## Production `unsafe` Boundaries

| Crate / File | Boundary | Required Safety Invariants |
| --- | --- | --- |
| `crates/mp_android/src/jni.rs` | Android JNI (`JavaVM::from_raw`, `JObject::from_raw`, JNI env method calls) | Raw `JavaVM*` and `jobject` pointers come from the live Android Activity / `android-activity` runtime for the duration of the attached thread call; local refs are never leaked or used after detach; exceptions are cleared or propagated without unwinding across FFI. |
| `crates/mp_audio/src/backend/android.rs` | Android AAudio C-ABI FFI (`AAudio_*`, `data_callback`, `error_callback`, `unsafe impl Send for AndroidStream`) | Stream builder is always deleted after stream open/failure; callback `user_data` points to heap-pinned `SharedState` that outlives the stream; audio thread only reads/writes bounded, lock-free/preallocated mixer buffers and never panics across `extern "C"`. |
| `crates/mp_audio/src/lib.rs` | Real-time audio callback `UnsafeCell` mixer handoff | The mixer is mutated exclusively from the single audio callback thread while the stream is active, or on the owning thread before start / after stop; sample-rate updates occur strictly before the stream starts pumping frames. |
| `crates/mp_script/src/wasm_shim.rs` | Browser `wasm32-unknown-unknown` C/C++ allocator & WASI stubs (`malloc`, `calloc`, `realloc`, `free`, `posix_memalign`, `aligned_alloc`, `memalign`, `__wasi_*`) | Every non-null allocation returned to C/C++ carries a 16-byte header storing the original layout size and alignment; `free`/`realloc` only receive pointers previously returned by this shim or null; out-pointers written by `__wasi_*` stubs are null-checked before dereferencing; C++ static constructors run once via `std::sync::Once`. |
| `crates/mp_cli/src/serve_command/session.rs` | Windows `kernel32` process-liveness check (`#[cfg(windows)]` `extern "system"`) | Only called with OS handles opened by `OpenProcess`; handles are unconditionally closed before returning; never called on Unix targets. |

## Test-Only `unsafe` (`GlobalAlloc` Harnesses)

Zero-allocation release gates use a `CountingAllocator` implementing `unsafe impl GlobalAlloc` that forwards directly to `std::alloc::System` while updating atomic counters on a per-thread or global basis:

- `crates/mp_audio/src/wav.rs` (unit test module)
- `crates/mp_audio/tests/support/mod.rs`
- `crates/mp_core/tests/zero_allocation_3d.rs`
- `crates/mp_mobile_kit/tests/zero_allocation.rs`
- `crates/mp_physics_2d/tests/zero_allocation.rs`
- `crates/mp_render/tests/zero_allocation.rs`
- `crates/mp_render_2d/tests/zero_allocation.rs`
- `crates/mp_render_3d/tests/zero_allocation.rs`
- `crates/mp_render_3d/tests/zero_allocation_phase3a.rs`
- `crates/mp_runtime/tests/support/mod.rs`
- `crates/mp_runtime/tests/zero_allocation.rs`
- `crates/mp_runtime/tests/zero_allocation_collision.rs`
- `crates/mp_runtime/tests/zero_allocation_grid.rs`
- `crates/mp_script/tests/zero_allocation.rs`
- `crates/mp_script/tests/verb_allocations.rs`

**Invariant:** `CountingAllocator` never modifies the `Layout`, pointer, or size passed to `System`, and counting logic itself never allocates.

## Non-`unsafe` Occurrences

The following files mention the word `unsafe` only in comments, string literals, diagnostic messages, keyword lists, or unit test inputs (no `unsafe` blocks or items):

- `crates/mp_cli/src/checkpoint_command/mod.rs`
- `crates/mp_cli/src/map_command/extract.rs`
- `crates/mp_cli/src/scaffold_names.rs`
- `crates/mp_cli/src/script_check/imports.rs`
- `crates/mp_cli/tests/checkpoint_and_filmstrip.rs`
- `crates/mp_core/src/serde_array.rs`
- `crates/mp_runtime/src/render_stage.rs`
- `crates/mp_runtime/src/tilemap_ops.rs`
- `crates/mp_script/src/bridge.rs`
- `crates/mp_script/src/bridge/stack.rs`
- `crates/mp_tools/src/bake_mesh/gltf_import.rs`
- `crates/mp_tools/src/bake_mesh/ktx2_pack.rs`
