fn main() {
    // Clap's generated parser needs more than Windows' 1 MiB default in debug
    // builds. Keep the event loop on the main thread and size its stack here.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=mp=/STACK:8388608");
    }
}
