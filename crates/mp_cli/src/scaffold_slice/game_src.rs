//! Template source strings for the playable `--template slice` starter.

/// Generated `core/src/lib.rs` for the starter game.
pub(crate) fn core_lib_rs(ident: &str) -> String {
    include_str!("templates/core_lib.rs.tmpl").replace("{ident}", ident)
}

/// Generated `scenes/main.scene.json` for the starter game.
pub(crate) fn main_scene_json(name: &str) -> String {
    include_str!("templates/main.scene.json.tmpl").replace("{name}", name)
}
