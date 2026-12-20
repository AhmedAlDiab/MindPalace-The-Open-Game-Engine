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

Unknown fields fail `mp validate` (with `hint`). Omit defaults.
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

Effects run at 60 Hz. `mp bake atlas <dir> --out assets/ui` packs PNGs.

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

- Labels shrink then `...`. `image`: atlas frame (`sprite`, optional `atlas`).
- `ModalStack` (depth 6), toasts, spotlight, `UiPass::{Base,Scroll(id),Overlay}`.

## Text-first diagnostics

`mp snap --scene scenes/main.scene.json --json --out frame.png` reports
widget rects, overflow warnings and non-zero `dropped_gesture_count`.
Diff by `kind` + `rect`, not `widget`.

Seed: `--seed` → manifest `default_seed` → **42** (snap included; never 1).
Surgical edits: `mp scene set <file> player.Transform.x 42 --dry-run --json`,
`mp scene patch <file> '[{...}]' --dry-run --json` — atomic validation;
failure, dry-run and no-op preserve bytes.
`--allow-invalid` writes with `written_invalid: true` and a stderr warning.
`mp snap --shots spec.json --json` renders store presets (`play-phone-1080x1920`,
`play-phone-1080x2340`, `play-tablet-7-1200x1920`, `play-tablet-10-1600x2560`,
`play-feature-1024x500`) with `safe_area` `[l,t,r,b]`, `hide_ui`, `input`, `ui`,
`state_hash`. `mp snap --date YYYY-MM-DD` matches `mp sim`. `mp scene set` supports
`.id`/`.name`. `mp new --genre arcade|puzzle|grid|card` scaffolds starters.
Diagnostics reflect `ui_set_*` mutations and emit `name`/`disabled`/`open`.
Widgets: `progress_bar`, `gauge`, `badge`, `radial_dial`, `grid`, `pin`.
Components: `ScreenSpace`, `ShapeSdf.clip_rect`. Prefabs: top-level `prefabs` +
tabular `instances:[{prefab,fields,rows}]`.
Toggle flips on Up after Down inside; scroll child drag hands off; Android clamps
active Move/Up/Cancel and drops out-of-canvas Down.
M12.9: `mp snap --matrix|--query E|--ascii|--dom|--crop W|x,y,w,h|--diff A B`
(CPU-only for `--ascii/--dom`); `mp fuzz --ticks N --repro-out repro.json`;
`mp verify --spec F` / `mp batch F` (in-process atomic pipeline). Repair hints
are untruncated.
