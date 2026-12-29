//! Obsidian Sanctum: real-engine 1280x720 3D showcase with 4x MSAA, CSM
//! directional moonlight, 12 dynamic point lights, procedural 256x256 stone
//! and bronze textures, and a crisp 2D hybrid HUD overlay.

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "showcase_sanctum/mod.rs"]
mod showcase_sanctum;

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;
    use std::process::ExitCode;

    let mut out = PathBuf::from("docs/images/obsidian-sanctum.png");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => match args.next() {
                Some(v) => out = PathBuf::from(v),
                None => {
                    eprintln!("error: --out needs a path");
                    return ExitCode::from(1);
                }
            },
            "--help" | "-h" => {
                println!("showcase_obsidian_sanctum [--out PATH]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown argument {other}");
                return ExitCode::from(1);
            }
        }
    }
    showcase_sanctum::run(&out)
}

#[cfg(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
))]
fn main() {}
