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

Unknown fields fail `mp validate` (`hint`). Omit defaults.
`ShapeSdf.z_layer` defaults 0; `TextMsdf` baseline `y + size * 0.33`.

`Collider2d`: `{"shape":{"Circle":{"radius":32}}}` (or `Aabb{half_extents}`),
optional `offset`, `layer` (1), `mask`, `is_trigger`.

## Effects blocks (top level, optional)

```json
{
  "tweens": [{ "entity": 1, "property": "position", "to": [270, 200, 0, 0], "seconds": 0.8 }],
  "particle_emitters": [{ "entity": 1, "rate": 20, "lifetime": 1.2, "burst": 8 }],
  "transitions": [{ "kind": "fade", "out_seconds": 0.4, "in_seconds": 0.4 }],
  "flipbooks": [{ "entity": 1, "atlas": "assets/fx.atlas.json", "frames": ["f0", "f1"], "fps": 8, "looping": true }]
}
```

Effects run at 60 Hz. `mp bake atlas <dir|png> --out <p>` packs PNGs: `--padding 2`, `--extrude 1`, `--max-size 2048`, `--pot`, `--no-trim` (keep borders).
`mp bake font <ttf|otf> --out <p>`: `--preset ascii|latin1|cyrillic|arabic-forms`, `--chars-file <rel>` merge into `--charset`.
`mp bake spine <json> --out <path>`: `--fps 60`, `--scale 1`; flattens Spine v3.8/v4.x → `.spine.baked.json` tracks.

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
widget rects, overflow warnings, non-zero `dropped_gesture_count`.
Diff `kind` + `rect`, not `widget`.

Seed: `--seed` → manifest → **42**. Edits: `mp scene set|patch <file> ... --dry-run --json`
(atomic; `--allow-invalid` warns). `mp snap --shots spec.json --json` renders Play Store
presets with `safe_area` `[l,t,r,b]`, `hide_ui`, `input`, `ui`, `state_hash`.
`mp snap --date YYYY-MM-DD`; `mp scene set` supports `.id`/`.name`.
`mp new --genre arcade|puzzle|grid|card`. Widgets: `progress_bar`, `gauge`, `badge`,
`radial_dial`, `grid`, `pin`. Components: `ScreenSpace`, `ShapeSdf.clip_rect`,
`Tilemap:{atlas?,tile_size,z_layer?,legend:{ch:{frame?,color?,solid?,tag?}},rows:[s]}`
(ASCII, `' '`/`.` air, <=512/axis, <=65536 cells). Prefabs: `prefabs` + `instances`.
`Material2d:{shader,params:[16]}` (64B uniform, `.wgsl` <=256KiB, `fn fs_material`;
validated by `mp validate`, hot-reloaded by `mp preview`).
Diagnostics reflect `ui_set_*` (`name`/`disabled`/`open`).
M12.9/M13: `mp snap --matrix|--query E|--ascii|--dom|--crop W|x,y,w,h|--diff A B`;
`mp fuzz --ticks N --repro-out f`; `mp verify --spec F` / `mp batch F`;
`mp verify-levels [PATH] [--filter S] [--jobs N] --json`.
M16.1/5.5.1: `mp bake mesh <glb|gltf> --out p`; `.scene3d.json` + `mp schema digest --3d`;
`mp capabilities --json`; `mp help search "<q>" --json`; `--expect-rev R` (exit 5); `mp scene undo`.
