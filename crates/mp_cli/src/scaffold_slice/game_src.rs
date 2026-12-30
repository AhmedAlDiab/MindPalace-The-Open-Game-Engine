//! Template source strings for the playable `--template slice` starter.

/// Generated `core/src/lib.rs` for the starter game.
pub(crate) fn core_lib_rs(ident: &str) -> String {
    include_str!("templates/core_lib.rs.tmpl").replace("{ident}", ident)
}

/// Generated `scenes/main.scene.json` for the starter game.
pub(crate) fn main_scene_json(name: &str) -> String {
    let escaped = serde_json::to_string(name).expect("project name serializes as JSON string");
    include_str!("templates/main.scene.json.tmpl").replace("\"{name}\"", &escaped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_scene_json_escapes_quotes_and_backslashes() {
        let special = "my \"cool\"\\slice";
        let text = main_scene_json(special);
        let scene = mp_schema::validate_scene("main.scene.json", &text)
            .expect("escaped slice scene JSON must validate");
        assert_eq!(scene.name, special);
    }
}
