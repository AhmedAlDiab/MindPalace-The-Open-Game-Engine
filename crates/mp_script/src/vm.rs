//! Sandboxed Luau VM with memory ceiling and deterministic instruction watchdog.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use mlua::{FromLuaMulti, IntoLuaMulti, Lua, Table, Value, VmState};
use mp_core::DeterministicRng;

use crate::bridge::LogRing;
use crate::sandbox::install_sandbox_with_log_ring;
use crate::{INSTRUCTION_LIMIT_MARKER, ScriptConfig, ScriptError, map_mlua_error};

/// Owns a sandboxed Luau [`Lua`] state, RNG, watchdog, and isolated log ring.
pub struct ScriptVm {
    lua: Lua,
    config: ScriptConfig,
    instructions: Arc<AtomicU32>,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
    log_ring: Arc<Mutex<LogRing>>,
}

impl ScriptVm {
    /// Construct a new sandboxed Luau VM with memory and instruction limits.
    pub fn new(config: ScriptConfig) -> Result<Self, ScriptError> {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        crate::wasm_shim::init_cpp_runtime();
        let lua = Lua::new();
        let instructions = Arc::new(AtomicU32::new(0));
        let standalone_rng = Arc::new(Mutex::new(DeterministicRng::new(config.seed)));
        let log_ring = Arc::new(Mutex::new(LogRing::new()));

        let limit = config.instruction_limit_per_tick;
        let counter = Arc::clone(&instructions);
        lua.set_interrupt(move |_| {
            let current = counter.fetch_add(1, Ordering::Relaxed);
            if current >= limit {
                return Err(mlua::Error::RuntimeError(
                    INSTRUCTION_LIMIT_MARKER.to_owned(),
                ));
            }
            Ok(VmState::Continue)
        });

        let _mp = install_sandbox_with_log_ring(
            &lua,
            &config,
            Arc::clone(&standalone_rng),
            Arc::clone(&instructions),
            Arc::clone(&log_ring),
        )?;

        Ok(Self {
            lua,
            config,
            instructions,
            standalone_rng,
            log_ring,
        })
    }

    /// Borrow the underlying `mlua::Lua` state.
    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// Active resource and sandbox configuration.
    pub fn config(&self) -> &ScriptConfig {
        &self.config
    }

    /// Current memory allocated inside Luau's own C allocator (bytes).
    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }

    /// Reset the per-invocation instruction watchdog counter to zero.
    pub fn reset_watchdog(&self) {
        self.instructions.store(0, Ordering::Relaxed);
    }

    /// Number of interrupt callbacks consumed by the most recent invocation.
    pub fn last_instructions(&self) -> u32 {
        self.instructions.load(Ordering::Relaxed)
    }

    /// Configured per-tick instruction watchdog limit.
    pub fn instruction_limit(&self) -> u32 {
        self.config.instruction_limit_per_tick
    }

    /// Drain only this VM's `mp.log` records into caller-owned buffers without allocating.
    ///
    /// `record_lengths[..count]` contains each record's byte length in `bytes`.
    /// Records are drained FIFO and only whole records are copied; if the next
    /// record does not fit, it remains queued. The fixed 64-record ring drops
    /// the oldest record on overflow, and each record is truncated to 256 bytes.
    pub fn drain_logs(&self, bytes: &mut [u8], record_lengths: &mut [usize]) -> usize {
        self.log_ring
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .drain(bytes, record_lengths)
    }

    /// Replace the standalone RNG seed (used when running without a `GameApp`).
    pub fn reseed_rng(&self, seed: u64) {
        if let Ok(mut rng) = self.standalone_rng.lock() {
            *rng = DeterministicRng::new(seed);
        }
    }

    /// Execute a full garbage collection cycle inside the Luau VM.
    pub fn gc_collect(&self) -> Result<(), ScriptError> {
        self.lua
            .gc_collect()
            .map_err(|err| map_mlua_error(err, "<gc>"))
    }

    /// Load and evaluate a Luau module chunk with the watchdog reset.
    pub fn eval_chunk(&self, name: &str, source: &str) -> Result<Value, ScriptError> {
        self.reset_watchdog();
        crate::bridge::with_log_ring(&self.log_ring, || {
            self.lua
                .load(source)
                .set_name(name)
                .eval::<Value>()
                .map_err(|err| map_mlua_error(err, name))
        })
    }

    /// Load a chunk expecting it to return a module table (or use globals).
    pub fn load_module(&self, name: &str, source: &str) -> Result<Table, ScriptError> {
        let value = self.eval_chunk(name, source)?;
        match value {
            Value::Table(table) => Ok(table),
            Value::Nil => self
                .lua
                .create_table()
                .map_err(|err| map_mlua_error(err, name)),
            _ => Err(ScriptError::Runtime(format!(
                "{name}: script module must return a table or nil"
            ))),
        }
    }

    /// Call a Lua function with the instruction watchdog reset.
    pub fn call<A, R>(&self, func: &mlua::Function, args: A, file: &str) -> Result<R, ScriptError>
    where
        A: IntoLuaMulti,
        R: FromLuaMulti,
    {
        self.reset_watchdog();
        crate::bridge::with_log_ring(&self.log_ring, || {
            func.call::<R>(args)
                .map_err(|err| map_mlua_error(err, file))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infinite_loop_trips_instruction_watchdog() {
        let cfg = ScriptConfig {
            instruction_limit_per_tick: 5_000,
            ..ScriptConfig::default()
        };
        let vm = ScriptVm::new(cfg).expect("vm init");
        let err = vm
            .eval_chunk("loop.luau", "--!strict\nwhile true do end\n")
            .expect_err("must abort");
        assert_eq!(err, ScriptError::InstructionLimit);
    }

    #[test]
    fn memory_bomb_trips_memory_limit() {
        let cfg = ScriptConfig {
            memory_limit_bytes: 512 * 1024,
            ..ScriptConfig::default()
        };
        let vm = ScriptVm::new(cfg).expect("vm init");
        let err = vm
            .eval_chunk(
                "oom.luau",
                "--!strict\nlocal t = {}\nlocal s = string.rep('a', 1024)\nfor i = 1, 2000 do t[i] = s .. tostring(i) end\n",
            )
            .expect_err("must hit memory limit");
        assert_eq!(err, ScriptError::MemoryLimit);
    }

    #[test]
    fn nondeterministic_and_unsafe_globals_are_blocked() {
        let vm = ScriptVm::new(ScriptConfig::default()).expect("vm init");
        let removed = vm
            .eval_chunk(
                "globals.luau",
                "return { io = io == nil, debug = debug == nil, loadfile = loadfile == nil, dofile = dofile == nil }",
            )
            .expect("check removed");
        let tbl = removed.as_table().expect("table");
        for key in ["io", "debug", "loadfile", "dofile"] {
            assert!(tbl.get::<bool>(key).expect("bool"), "{key} must be nil");
        }
        for expr in [
            "math.random()",
            "math.randomseed(1)",
            "os.clock()",
            "os.time()",
            "os.date()",
        ] {
            let err = vm
                .eval_chunk("banned.luau", &format!("return {expr}"))
                .expect_err("must be blocked");
            assert!(
                matches!(err, ScriptError::SandboxViolation(_)),
                "{expr} returned {err:?}"
            );
        }
    }

    #[test]
    fn require_rejects_escape_paths() {
        let vm = ScriptVm::new(ScriptConfig {
            root_dir: Some(std::env::temp_dir()),
            ..ScriptConfig::default()
        })
        .expect("vm init");
        for bad in ["../secret", "/etc/passwd", "\\windows\\a", "C:\\a\\b"] {
            let err = vm
                .eval_chunk("req.luau", &format!("return require({bad:?})"))
                .expect_err("escape must fail");
            assert!(
                matches!(err, ScriptError::SandboxViolation(_)),
                "{bad} returned {err:?}"
            );
        }
    }

    #[test]
    fn deterministic_math_and_rng_match_across_vms() {
        let code = "return { mp.sin(0.75), mp.cos(0.75), mp.rng(), mp.rng_range(10, 20) }";
        let vm_a = ScriptVm::new(ScriptConfig {
            seed: 99,
            ..ScriptConfig::default()
        })
        .expect("vm_a");
        let vm_b = ScriptVm::new(ScriptConfig {
            seed: 99,
            ..ScriptConfig::default()
        })
        .expect("vm_b");
        let a = vm_a.eval_chunk("det.luau", code).expect("eval a");
        let b = vm_b.eval_chunk("det.luau", code).expect("eval b");
        let (ta, tb) = (a.as_table().unwrap(), b.as_table().unwrap());
        for i in 1..=4 {
            assert_eq!(ta.get::<f64>(i).unwrap(), tb.get::<f64>(i).unwrap());
        }
    }

    #[test]
    fn watchdog_resets_between_eval_and_call_after_limit_errors() {
        const LIMIT: u32 = 5_000;
        let vm = ScriptVm::new(ScriptConfig {
            instruction_limit_per_tick: LIMIT,
            ..ScriptConfig::default()
        })
        .expect("vm");
        let trip = vm
            .eval_chunk("loop.luau", "--!strict\nwhile true do end\n")
            .expect_err("eval must trip");
        assert_eq!(trip, ScriptError::InstructionLimit);
        assert!(vm.last_instructions() >= LIMIT);
        assert!(
            vm.eval_chunk(
                "reset.luau",
                "local s = 0 for i = 1, 200 do s += i end return s",
            )
            .is_ok(),
            "eval_chunk must reset the watchdog"
        );
        assert!(vm.last_instructions() < LIMIT);

        let loop_fn = match vm
            .eval_chunk("fn.luau", "return function() while true do end end")
            .expect("loop function")
        {
            Value::Function(function) => function,
            _ => panic!("expected function"),
        };
        assert_eq!(
            vm.call::<_, ()>(&loop_fn, (), "loop.luau").unwrap_err(),
            ScriptError::InstructionLimit
        );
        assert!(vm.last_instructions() >= LIMIT);
        let ok_fn = match vm
            .eval_chunk(
                "ok.luau",
                "return function() local s = 0 for i = 1, 200 do s += i end return s end",
            )
            .expect("ok function")
        {
            Value::Function(function) => function,
            _ => panic!("expected function"),
        };
        let _: Value = vm
            .call(&ok_fn, (), "ok.luau")
            .expect("call must reset the watchdog");
        assert!(vm.last_instructions() < LIMIT);
    }

    #[test]
    fn failed_require_does_not_reset_instruction_watchdog() {
        const LIMIT: u32 = 2_000;
        let root =
            std::env::temp_dir().join(format!("mp-script-req-budget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create require root");
        std::fs::write(
            root.join("heavy.luau"),
            "local s = 0 for i = 1, 5000 do s += i end return { sum = s }\n",
        )
        .expect("write heavy module");
        let vm = ScriptVm::new(ScriptConfig {
            instruction_limit_per_tick: LIMIT,
            root_dir: Some(root.clone()),
            ..ScriptConfig::default()
        })
        .expect("vm");
        let err = vm
            .eval_chunk(
                "require_loop.luau",
                "local n = 0 while true do n += 1 pcall(require, 'missing' .. n) end",
            )
            .expect_err("varying missing requires must hit instruction limit");
        assert_eq!(err, ScriptError::InstructionLimit);
        let body_err = vm
            .eval_chunk("heavy_caller.luau", "return require('heavy')")
            .expect_err("valid module body must share the caller's instruction budget");
        assert!(
            matches!(body_err, ScriptError::Runtime(ref msg) if msg.contains("heavy.luau") && msg.contains("instruction limit")),
            "expected heavy.luau instruction limit, got {body_err:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
