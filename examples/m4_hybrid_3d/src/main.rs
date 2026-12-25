//! Host snapshot binary: renders the hybrid 3D scene offscreen to a PNG.

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[allow(dead_code)] // the Android host uses items the snapshot does not
#[path = "scene.rs"]
mod scene;
#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "snapshot.rs"]
mod snapshot;

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;
    use std::process::ExitCode;

    let mut path = PathBuf::from("../m4-hybrid-3d.png");
    let mut width = 1080_u32;
    let mut height = 2400_u32;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snapshot" => match args.next() {
                Some(value) => path = PathBuf::from(value),
                None => return usage_error("--snapshot needs a path"),
            },
            "--width" => match args.next().and_then(|v| v.parse().ok()) {
                Some(value) => width = value,
                None => return usage_error("--width needs an integer"),
            },
            "--height" => match args.next().and_then(|v| v.parse().ok()) {
                Some(value) => height = value,
                None => return usage_error("--height needs an integer"),
            },
            "--help" | "-h" => {
                println!(
                    "m4_hybrid_3d [--snapshot PATH] [--width N] [--height N]\n\
                     Renders the M4 hybrid 3D scene to a PNG (default ../m4-hybrid-3d.png, 1080x2400)."
                );
                return ExitCode::SUCCESS;
            }
            other => return usage_error(&format!("unknown argument {other}")),
        }
    }
    snapshot::run(&path, width, height)
}

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
fn usage_error(message: &str) -> std::process::ExitCode {
    eprintln!("error: {message}");
    std::process::ExitCode::from(1)
}

#[cfg(target_os = "android")]
fn main() {}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn main() {}
