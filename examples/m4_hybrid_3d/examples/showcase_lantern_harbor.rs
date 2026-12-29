//! Lantern Harbor: real-engine 1280x720 atmospheric 2D showcase featuring
//! custom WGSL sky, shimmering water reflection, and volumetric glow shaders,
//! a procedural 1024x512 painterly atlas, catenary lantern ropes, particles,
//! and a cozy-RPG SDF + MSDF HUD.

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "showcase_harbor/mod.rs"]
mod showcase_harbor;

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;
    use std::process::ExitCode;

    let mut out = PathBuf::from("docs/images/lantern-harbor.png");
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
                println!("showcase_lantern_harbor [--out PATH]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown argument {other}");
                return ExitCode::from(1);
            }
        }
    }
    showcase_harbor::run(&out)
}

#[cfg(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
))]
fn main() {}
