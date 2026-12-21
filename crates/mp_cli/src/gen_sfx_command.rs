//! `mp gen sfx`: deterministic procedural SFX WAV generator with path containment.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json_with};
use mp_runtime::audio::{SfxPreset, bake_sfx_preset, encode_wav_pcm16};

pub struct GenSfxOptions {
    pub path: PathBuf,
    pub presets: Vec<String>,
    pub seed: u64,
    pub out: String,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: GenSfxOptions) -> Result<u8, CliError> {
    if opts.presets.is_empty() {
        return fail(&opts, "no presets specified; pass --preset <name,...>");
    }
    let mut parsed = BTreeSet::new();
    for raw in &opts.presets {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return fail(&opts, "empty preset name in --preset");
        }
        let Some(p) = SfxPreset::parse(trimmed) else {
            let valid: Vec<&str> = SfxPreset::ALL.iter().map(|v| v.name()).collect();
            return fail(
                &opts,
                format!("unknown preset `{trimmed}`; valid: {}", valid.join(", ")),
            );
        };
        parsed.insert(p);
    }

    let root = mp_platform::assets::absolute(&opts.path);
    let rel_out = match validate_rel_out(&root, &opts.out) {
        Ok(r) => r,
        Err(msg) => return fail(&opts, msg),
    };
    let out_dir = root.join(&rel_out);
    if let Err(err) = std::fs::create_dir_all(&out_dir) {
        return fail(&opts, format!("could not create output dir: {err}"));
    }
    let rel_out_str = to_forward_slash(&rel_out);

    let mut files = Vec::with_capacity(parsed.len());
    for preset in parsed {
        let clip = bake_sfx_preset(preset, opts.seed);
        let wav = encode_wav_pcm16(&clip);
        let name = format!("{}.wav", preset.name());
        let file_path = out_dir.join(&name);
        if let Err(err) = std::fs::write(&file_path, &wav) {
            return fail(&opts, format!("failed writing {name}: {err}"));
        }
        let rel_file = format!("{rel_out_str}/{name}");
        files.push(json!({
            "preset": preset.name(),
            "path": rel_file,
            "bytes": wav.len(),
            "frames": clip.frames(),
            "sample_rate": clip.sample_rate(),
            "digest": fnv1a_hex(&wav),
        }));
    }

    if opts.json {
        print_json_with(
            &json!({
                "ok": true,
                "seed": opts.seed,
                "out": rel_out_str,
                "files": files,
            }),
            opts.verbose,
        );
    } else {
        println!(
            "generated {} SFX WAV(s) in {rel_out_str} (seed {})",
            files.len(),
            opts.seed
        );
    }
    Ok(0)
}

fn fail(opts: &GenSfxOptions, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "error": message,
            }),
            opts.verbose,
        );
        Ok(EXIT_VALIDATION)
    } else {
        Err(CliError::validation(message))
    }
}

fn validate_rel_out(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("output directory must not be empty".to_owned());
    }
    if is_rooted_or_prefixed(trimmed) {
        return Err(format!("output path must be relative: {trimmed}"));
    }
    mp_platform::assets::resolve_within(root, root, trimmed)
        .map_err(|err| format!("output path escapes project root: {err}"))
}

fn is_rooted_or_prefixed(raw: &str) -> bool {
    let p = Path::new(raw);
    let bytes = raw.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    p.is_absolute() || p.has_root() || raw.starts_with('/') || raw.starts_with('\\') || has_drive
}

fn to_forward_slash(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}
