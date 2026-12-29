//! Aegis Protocol: real-engine 1280x720 isometric 3D mech tactics showcase
//! featuring orthographic `Camera3D`, 4x MSAA, CSM shadows, 8 dynamic point
//! lights, translucent tactical grid overlays, plasma targeting FX, and a
//! `Camera3D::project_to_canvas` floating 2D tactical HUD.

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
#[path = "showcase_aegis/mod.rs"]
mod showcase_aegis;

#[cfg(not(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
)))]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;
    use std::process::ExitCode;

    let mut out = PathBuf::from("docs/images/aegis-protocol.png");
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
                println!("showcase_aegis_protocol [--out PATH]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown argument {other}");
                return ExitCode::from(1);
            }
        }
    }
    showcase_aegis::run(&out)
}

#[cfg(any(
    target_os = "android",
    all(target_arch = "wasm32", target_os = "unknown")
))]
fn main() {}
