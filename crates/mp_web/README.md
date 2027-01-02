# mindpalace-web

Browser host foundation for MindPalace WebAssembly builds (WebGPU with WebGL2 fallback and optional Luau scripting).

Part of [MindPalace — The Open Game Engine](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine).

## Usage

```toml
[dependencies]
mindpalace-web = { version = "0.22.0", features = ["scripting"] }
```

Rust crate import: `use mp_web::*;`

## Minimal Starter Manifests

Copy these two files into a web bundle root as `mp_web.json` and `scenes/main.scene.json`.

`mp_web.json`:

```json
{
  "format": 1,
  "project_id": "com.example.starter",
  "scene": "scenes/main.scene.json",
  "seed": 42,
  "backend": "auto",
  "assets": ["scenes/main.scene.json"]
}
```

`scenes/main.scene.json`:

```json
{
  "version": 1,
  "name": "starter",
  "canvas": { "width": 720, "height": 1280, "background": [0.08, 0.1, 0.16, 1.0] },
  "root_entities": [
    {
      "id": 1,
      "name": "card",
      "components": {
        "Transform": { "x": 360.0, "y": 640.0 },
        "ShapeSdf": {
          "shape": "rounded_rect",
          "size": [240.0, 140.0],
          "corner_radius": 20.0,
          "fill": [0.24, 0.62, 0.96, 1.0]
        }
      }
    }
  ]
}
```

## Documentation

- [API Reference (docs.rs/mindpalace-web)](https://docs.rs/mindpalace-web)
- [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki)
- [Agent quick reference (`llms.txt`)](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt)

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/LICENSE-APACHE))
- MIT License ([LICENSE-MIT](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/LICENSE-MIT))

at your option.
