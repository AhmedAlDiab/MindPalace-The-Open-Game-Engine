# Scenes & UI

```json
{"version":1,"name":"Game","canvas":{"width":540,"height":1200},
 "root_entities":[{"id":1,"name":"player","components":{
   "Transform":{"x":270,"y":900},
   "ShapeSdf":{"shape":"circle","size":[64,64],"fill":[1,0,0,1]}}}]}
```

`mp validate` rejects unknown fields (`hint`; `EMPTY_TEXT`/`ZERO_SCALE` warn). `ShapeSdf.z_layer` default 0;
`TextMsdf` baseline `y + size * 0.33`. `Visible` hides entities non-destructively.

`Collider2d`: `{"shape":{"Circle":{"radius":32}}}` (or `Aabb{half_extents}`),
optional `offset`, `layer` (1), `mask`, `is_trigger`.

Optional top-level effects (60 Hz) and UI:

```json
{"tweens":[{"entity":1,"property":"position","to":[270,200,0,0],"seconds":0.8}],
 "particle_emitters":[{"entity":1,"rate":20,"lifetime":1.2,"burst":8}],
 "transitions":[{"kind":"fade","out_seconds":0.4,"in_seconds":0.4}],
 "flipbooks":[{"entity":1,"atlas":"fx.atlas.json","frames":["f0","f1"],"fps":8,"looping":true}],
 "ui":{"root":{"type":"stack","direction":"column","gap":16,"children":[
   {"type":"text","name":"score","text":"Score","size":28,"width":300,"height":40},
   {"type":"button","label":"Play","width":220,"height":72},
   {"type":"toggle","label":"Sound","on":true,"width":180,"height":64},
   {"type":"slider","value":0.6,"min":0,"max":1,"width":300,"height":48},
   {"type":"image","sprite":"icon","atlas":"ui.atlas.json","width":64,"height":64}]}}}
```

`mp bake atlas <dir|png> --out <p>`: `--padding 2 --extrude 1 --max-size 2048`, `--pot`, `--no-trim`.
`mp bake font <ttf|otf> --out <p>`: `--preset ascii|latin1|cyrillic|arabic-forms`, `--chars-file <rel>` + `--charset`.
`mp bake spine <json> --out <path>`: `--fps 60 --scale 1`, v3.8/v4.x to `.spine.baked.json`.

Labels shrink then `...`. `scroll` (`max_offset`), `modal` (`open`) take `children`.
`ModalStack` depth 6; `UiPass::{Base,Scroll(id),Overlay}`.

Luau `mp.ui_create_badge(name,label)`: unique name, <=96 B label. Caps: 256 widgets,
256 names (1-32 B), 128 Text. Queue: 256 entries, last per name/kind; true doesn't
guarantee a match. `mp.ui_text(name,text)` truncates at 96 B (Text/Button/Toggle/Badge),
`mp.ui_color(name,r,g,b,a)` Image only (0..1), `mp.ui_toggle(name,on)` Toggle,
`mp.ui_slider(name,value)` Slider, `mp.ui_visible(name,visible)`/`mp.ui_disabled(name,disabled)` subtrees.

Rust: `ui_set_{label,toggle,slider,scroll_offset,modal_open,visible,disabled}(name,v)`.
`StrokeBuffer`, `WidgetEvent::DetentTick`, opt-in `request_clipboard_read()`,
`request_ime_show/hide()`.
`mp_runtime::grid` (0-alloc): `SquareGrid IsoGrid HexGrid GridSearchScratch`
(`flood_fill connected_components bfs_path astar_path`), `FixedGraph PulseRouter Polyomino OccupancyBoard EdgeSockets`.
`Tilemap`: `app.tilemap_{at,is_solid,query_aabb,raycast,resolve_aabb_move}`.
`GamePlugin::{levels,solve_level}`.

`mp snap --scene scenes/main.scene.json --json --out frame.png`: rects, overflow,
nonzero `dropped_gesture_count`. Diff `kind` + `rect`, not `widget`.

`--seed` > manifest > 42. `mp scene set|patch <file> ... --dry-run --json`
(atomic; `--allow-invalid` warns). `mp snap --shots spec.json --json`: Play presets,
`safe_area` `[l,t,r,b]`, `hide_ui input ui state_hash`.
`mp snap --date YYYY-MM-DD`; `mp scene set`: `.id`/`.name`.
`mp new --genre arcade|puzzle|grid|card`. Widgets: `progress_bar gauge badge radial_dial grid pin`.
`ScreenSpace`, `ShapeSdf.clip_rect`,
`Tilemap:{atlas?,tile_size,z_layer?,legend:{ch:{frame?,color?,solid?,tag?}},rows:[s]}`
(ASCII, `' '`/`.` air, <=512/axis, <=65536 cells). Prefabs: `prefabs` + `instances`.
`Material2d:{shader,params:[16]}` (64B uniform, `.wgsl` <=256KiB, `fn fs_material`;
`mp validate`, hot reload `mp preview`).
`mp snap --matrix|--query E|--ascii|--dom|--crop W|x,y,w,h|--diff A B`;
`mp fuzz --ticks N --repro-out f`; `mp verify --spec F` / `mp batch F`;
`mp verify-levels [PATH] [--filter S] [--jobs N] --json`.
`mp bake mesh <glb|gltf> --out p`; `.scene3d.json` + `mp schema digest --3d`;
`mp capabilities --json`; `mp help search "<q>" --json`; `--expect-rev R` (exit 5); `mp scene undo`.
