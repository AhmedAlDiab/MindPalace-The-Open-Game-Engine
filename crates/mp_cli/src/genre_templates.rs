//! Standalone genre starter scenes for `mp new --genre arcade|puzzle|grid|card`.

use std::path::Path;

use crate::CliError;

/// Supported standalone starter genres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Arcade,
    Puzzle,
    Grid,
    Card,
}

impl Genre {
    pub fn parse(raw: &str) -> Result<Self, CliError> {
        match raw {
            "arcade" => Ok(Self::Arcade),
            "puzzle" => Ok(Self::Puzzle),
            "grid" => Ok(Self::Grid),
            "card" => Ok(Self::Card),
            other => Err(CliError::validation(format!(
                "unknown genre `{other}`; expected `arcade`, `puzzle`, `grid` or `card`"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Arcade => "arcade",
            Self::Puzzle => "puzzle",
            Self::Grid => "grid",
            Self::Card => "card",
        }
    }

    pub fn scene_json(self) -> &'static str {
        match self {
            Self::Arcade => ARCADE_SCENE,
            Self::Puzzle => PUZZLE_SCENE,
            Self::Grid => GRID_SCENE,
            Self::Card => CARD_SCENE,
        }
    }
}

/// Write the selected genre's starter `scenes/main.scene.json`.
pub fn apply_genre(root: &Path, genre: Genre) -> Result<(), CliError> {
    let scene_path = root.join("scenes/main.scene.json");
    if let Some(parent) = scene_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    std::fs::write(&scene_path, genre.scene_json())
        .map_err(|e| CliError::asset(format!("could not write {}: {e}", scene_path.display())))
}

const ARCADE_SCENE: &str = r#"{
  "version": 1,
  "name": "arcade_starter",
  "demo_motion": true,
  "canvas": { "width": 540, "height": 960, "background": [0.05, 0.07, 0.14, 1.0] },
  "root_entities": [
    {
      "id": 1,
      "name": "player",
      "components": {
        "Transform": { "x": 270.0, "y": 760.0 },
        "ShapeSdf": { "shape": "circle", "size": [52.0, 52.0], "fill": [0.35, 0.85, 1.0, 1.0] }
      }
    },
    {
      "id": 2,
      "name": "target",
      "components": {
        "Transform": { "x": 270.0, "y": 240.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [72.0, 72.0], "corner_radius": 14.0, "fill": [1.0, 0.45, 0.35, 1.0] }
      }
    }
  ],
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 12,
      "children": [
        { "type": "text", "name": "score_label", "text": "Score: 0", "size": 28, "width": 220, "height": 40 },
        { "type": "button", "name": "start_btn", "label": "Start", "width": 180, "height": 80 }
      ]
    }
  }
}
"#;

const PUZZLE_SCENE: &str = r#"{
  "version": 1,
  "name": "puzzle_starter",
  "demo_motion": false,
  "canvas": { "width": 540, "height": 960, "background": [0.09, 0.08, 0.14, 1.0] },
  "root_entities": [
    {
      "id": 1,
      "name": "board_bg",
      "components": {
        "Transform": { "x": 270.0, "y": 480.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [420.0, 420.0], "corner_radius": 24.0, "fill": [0.16, 0.15, 0.24, 1.0] }
      }
    },
    {
      "id": 2,
      "name": "gem_a",
      "components": {
        "Transform": { "x": 210.0, "y": 420.0 },
        "ShapeSdf": { "shape": "circle", "size": [80.0, 80.0], "fill": [0.95, 0.72, 0.25, 1.0] }
      }
    },
    {
      "id": 3,
      "name": "gem_b",
      "components": {
        "Transform": { "x": 330.0, "y": 420.0 },
        "ShapeSdf": { "shape": "circle", "size": [80.0, 80.0], "fill": [0.35, 0.85, 0.65, 1.0] }
      }
    }
  ],
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 12,
      "children": [
        { "type": "text", "name": "moves_label", "text": "Moves: 20", "size": 28, "width": 220, "height": 40 },
        { "type": "button", "name": "reset_btn", "label": "Reset", "width": 160, "height": 80 }
      ]
    }
  }
}
"#;

const GRID_SCENE: &str = r#"{
  "version": 1,
  "name": "grid_starter",
  "demo_motion": false,
  "canvas": { "width": 540, "height": 960, "background": [0.06, 0.10, 0.12, 1.0] },
  "prefabs": {
    "tile": {
      "components": {
        "Transform": { "x": 0.0, "y": 0.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [88.0, 88.0], "corner_radius": 12.0, "fill": [0.22, 0.34, 0.42, 1.0] }
      }
    }
  },
  "instances": [
    {
      "prefab": "tile",
      "fields": ["id", "name", "x", "y"],
      "rows": [
        [10, "c0_0", 120.0, 320.0], [11, "c1_0", 220.0, 320.0], [12, "c2_0", 320.0, 320.0], [13, "c3_0", 420.0, 320.0],
        [14, "c0_1", 120.0, 420.0], [15, "c1_1", 220.0, 420.0], [16, "c2_1", 320.0, 420.0], [17, "c3_1", 420.0, 420.0],
        [18, "c0_2", 120.0, 520.0], [19, "c1_2", 220.0, 520.0], [20, "c2_2", 320.0, 520.0], [21, "c3_2", 420.0, 520.0],
        [22, "c0_3", 120.0, 620.0], [23, "c1_3", 220.0, 620.0], [24, "c2_3", 320.0, 620.0], [25, "c3_3", 420.0, 620.0]
      ]
    }
  ],
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 12,
      "children": [
        { "type": "text", "name": "status_label", "text": "Grid 4x4", "size": 28, "width": 220, "height": 40 }
      ]
    }
  }
}
"#;

const CARD_SCENE: &str = r#"{
  "version": 1,
  "name": "card_starter",
  "demo_motion": false,
  "canvas": { "width": 540, "height": 960, "background": [0.06, 0.22, 0.14, 1.0] },
  "root_entities": [
    {
      "id": 1,
      "name": "card_slot_0",
      "components": {
        "Transform": { "x": 140.0, "y": 640.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [110.0, 156.0], "corner_radius": 14.0, "fill": [0.95, 0.94, 0.90, 1.0] }
      }
    },
    {
      "id": 2,
      "name": "card_slot_1",
      "components": {
        "Transform": { "x": 270.0, "y": 640.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [110.0, 156.0], "corner_radius": 14.0, "fill": [0.95, 0.94, 0.90, 1.0] }
      }
    },
    {
      "id": 3,
      "name": "card_slot_2",
      "components": {
        "Transform": { "x": 400.0, "y": 640.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [110.0, 156.0], "corner_radius": 14.0, "fill": [0.95, 0.94, 0.90, 1.0] }
      }
    }
  ],
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 12,
      "children": [
        { "type": "text", "name": "turn_label", "text": "Turn 1", "size": 28, "width": 220, "height": 40 },
        { "type": "button", "name": "draw_btn", "label": "Draw", "width": 160, "height": 80 }
      ]
    }
  }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_genre_starter_scenes_pass_schema_validation() {
        for genre in [Genre::Arcade, Genre::Puzzle, Genre::Grid, Genre::Card] {
            mp_schema::validate_scene(genre.as_str(), genre.scene_json())
                .unwrap_or_else(|report| panic!("{} starter invalid: {report:?}", genre.as_str()));
        }
    }
}
