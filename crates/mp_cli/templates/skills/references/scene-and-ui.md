# Scenes & UI reference

## Minimal scene

```json
{
  "version": 1,
  "name": "My Game",
  "canvas": { "width": 540, "height": 1200 },
  "root_entities": [{
    "id": 1, "name": "player",
    "components": {
      "Transform": { "x": 270, "y": 900 },
      "ShapeSdf": {
        "shape": "circle", "size": [64, 64],
        "fill": [0.9, 0.4, 0.3, 1.0]
      }
    }
  }]
}
```

All fields are strict; unknown fields fail `mp validate` (with `hint`).
Optional fields omit when default — keep JSON minimal.
`ShapeSdf.z_layer` defaults to 0. `TextMsdf` baseline is `y + size * 0.33`.

`Collider2d`: `{"shape":{"Circle":{"radius":32}}}` (or `Aabb{half_extents}`),
optional `offset`, `layer` (1), `mask`, `is_trigger`.

## Effects blocks (top level, all optional)

```json
{
  "tweens": [{ "entity": 1, "property": "position", "to": [270, 200, 0, 0], "seconds": 0.8 }],
  "particle_emitters": [{ "entity": 1, "rate": 20, "lifetime": 1.2, "burst": 8 }],
  "transitions": [{ "kind": "fade", "out_seconds": 0.4, "in_seconds": 0.4 }],
  "flipbooks": [{ "entity": 1, "atlas": "assets/fx.atlas.json", "frames": ["f0", "f1"], "fps": 8, "looping": true }]
}
```

Tweens/emitters/transitions/flipbooks auto-run in the 60 Hz tick (byte-identical
without them). `mp bake atlas <dir> --out assets/ui` packs PNGs.

## UI tree

```json
{
  "ui": {
    "theme": { "accent": [0.35, 0.75, 1.0, 1.0], "corner_radius": 18 },
    "root": {
      "type": "stack", "direction": "column", "gap": 16, "padding": [24, 24, 24, 24],
      "children": [
        { "type": "text", "text": "Score", "size": 28, "width": 300, "height": 40 },
        { "type": "button", "label": "Play", "width": 220, "height": 72 },
        { "type": "toggle", "label": "Sound", "on": true, "width": 180, "height": 64 },
        { "type": "slider", "value": 0.6, "min": 0, "max": 1, "width": 300, "height": 48 },
        { "type": "image", "sprite": "icon", "atlas": "ui.atlas.json", "width": 64, "height": 64 },
        { "type": "scroll", "width": 300, "height": 180, "max_offset": 120, "children": [
          { "type": "button", "label": "Row", "width": 260, "height": 64 }
        ]},
        { "type": "modal", "open": false, "children": [
          { "type": "button", "label": "OK", "width": 200, "height": 72 }
        ]}
      ]
    }
  }
}
```

- Labels shrink then `...`; wrap breaks words when needed.
- `image` draws one atlas frame (`sprite` + optional `atlas`); omit `width`/
  `height` for source size. Hosts use `ui::ui_tree_for(app)`.
- `ModalStack` (depth 6): Back pops one level; only the top subtree is
  hittable. Rust: `tree.handle_back(&mut sink)` → `WidgetEvent::ModalDismissed`.
- Toasts: `tree.toasts_mut().push("Saved", 3.0)`; never block touches.
- Spotlight: `tree.spotlight_mut().set(UIRect{..})` — outside taps eaten,
  inside passes through.
- Render: `emit_ui_pass` with `UiPass::{Base,Scroll(id),Overlay}`.

## Text-first diagnostics

Before opening PNGs, `mp snap --scene scenes/main.scene.json --json --out frame.png`
reports widget rects, truncation/overflow flags and warnings.
`widget` is not stable; diff by `kind` + `rect`.

Seed: `--seed` → manifest `default_seed` → **42** (snap included; never 1).
Surgical edits: `mp scene set <file> player.Transform.x 42 --dry-run --json`,
`mp scene patch <file> '[{...}]' --dry-run --json` — validated and atomic;
bytes preserved on failure, dry-run and no-op.
`--allow-invalid` writes with `written_invalid: true` and a stderr warning.
`mp snap` requires `--scene PATH` (scene file or project directory).
Toggle needs Down inside before Up flips it. Dragging a scroll child hands
off to its container; captured moves stay in UI until Up/Cancel.
