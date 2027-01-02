# mindpalace-android

Android `GameActivity` host: lifecycle pump, surface recreation, JNI event router, and feature-gated Play SDK adapters (`admob` XOR `levelplay`).

Part of [MindPalace — The Open Game Engine](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine).

## Usage

```toml
[dependencies]
mindpalace-android = { version = "0.22.0", features = ["admob"] }
```

Rust crate import: `use mp_android::*;`

## Documentation

- [API Reference (docs.rs/mindpalace-android)](https://docs.rs/mindpalace-android)
- [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki)
- [Agent quick reference (`llms.txt`)](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt)

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/LICENSE-APACHE))
- MIT License ([LICENSE-MIT](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/LICENSE-MIT))

at your option.
