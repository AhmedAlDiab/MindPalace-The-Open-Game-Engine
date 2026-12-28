//! Text and JSON rendering for mp schema digest.
//!
//! Split from [super] so each file stays small: the model decides *what* a
//! digest contains, this module decides how it reads.

use serde_json::{Value, json};

use super::{Digest, MAX_DIGEST_3D_BYTES, MAX_DIGEST_BYTES};

/// Render the text form and enforce the 2D or 3D digest byte ceiling.
pub fn check_digest_ceiling(digest: &Digest, three_d: bool) -> Result<String, String> {
    let text = render_text(digest);
    let (label, ceiling) = if three_d {
        ("3D", MAX_DIGEST_3D_BYTES)
    } else {
        ("2D", MAX_DIGEST_BYTES)
    };
    if text.len() > ceiling {
        return Err(format!(
            "{label} schema digest is {} B, exceeding ceiling {ceiling} B",
            text.len()
        ));
    }
    Ok(text)
}

/// Render the text form. One line per definition.
pub fn render_text(digest: &Digest) -> String {
    let mut out = String::with_capacity(MAX_DIGEST_BYTES);
    out.push_str(&format!("scene v{}\n", digest.scene_version));
    for component in &digest.components {
        if !component.variants.is_empty() {
            out.push_str(&component.name);
            out.push('=');
            out.push_str(&component.variants.join("|"));
            out.push('\n');
            continue;
        }
        out.push_str(&component.name);
        out.push('{');
        for (index, field) in component.fields.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&field.name);
            out.push(':');
            out.push_str(&field.ty);
            if field.optional {
                out.push('?');
            }
        }
        out.push_str("}\n");
    }
    out
}

/// Render the compact JSON form (fields as `"name:type"` tokens).
pub fn render_json(digest: &Digest) -> Value {
    let components: Vec<Value> = digest
        .components
        .iter()
        .map(|component| {
            if !component.variants.is_empty() {
                json!({ "name": component.name, "variants": component.variants })
            } else {
                let fields: Vec<String> = component
                    .fields
                    .iter()
                    .map(|field| {
                        format!(
                            "{}:{}{}",
                            field.name,
                            field.ty,
                            if field.optional { "?" } else { "" }
                        )
                    })
                    .collect();
                json!({ "name": component.name, "fields": fields })
            }
        })
        .collect();
    json!({
        "ok": true,
        "scene_version": digest.scene_version,
        "components": components,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema_digest::digest;
    use crate::schema_digest::test_schema::sample;

    #[test]
    fn text_form_is_one_line_per_definition() {
        let text = render_text(&digest(&sample()));
        assert!(text.starts_with("scene v1\n"), "{text}");
        assert!(
            text.contains("Scene{camera:Camera2D?,name:s,version:i}"),
            "{text}"
        );
        assert!(text.contains("ShapeKind=circle|box"), "{text}");
    }

    #[test]
    fn json_form_keeps_field_tokens_compact() {
        let value = render_json(&digest(&sample()));
        assert_eq!(value["scene_version"], 1);
        let scene = value["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "Scene")
            .unwrap();
        assert_eq!(scene["fields"][0], "camera:Camera2D?");
    }

    #[test]
    fn real_scene_schema_text_fits_the_digest_budget() {
        // The generated schema is ~31 KB; the digest must stay under 2 KB so an
        // agent can always afford it instead of paging the schema in.
        let digest = digest(&mp_tools::scene_schema_value());
        let text = render_text(&digest);
        assert!(
            text.len() <= MAX_DIGEST_BYTES,
            "digest is {} B, cap {MAX_DIGEST_BYTES}",
            text.len()
        );
        assert!(
            digest.components.len() >= 10,
            "{:?}",
            digest.components.len()
        );
        assert!(
            text.contains("Transform{"),
            "{}",
            &text[..text.len().min(400)]
        );
    }

    #[test]
    fn real_scene3d_schema_text_fits_the_digest_budget() {
        let digest = digest(&mp_tools::scene3d_schema_value());
        let text = check_digest_ceiling(&digest, true).expect("3D digest fits ceiling");
        assert!(
            text.len() <= MAX_DIGEST_3D_BYTES,
            "3D digest is {} B, cap {MAX_DIGEST_3D_BYTES}",
            text.len()
        );
    }

    #[test]
    fn over_cap_digest_is_rejected_for_2d_and_3d() {
        let oversized = Digest {
            scene_version: 1,
            components: vec![super::super::ComponentDigest {
                name: "Huge".to_owned(),
                fields: (0..200)
                    .map(|i| super::super::FieldDigest {
                        name: format!("field_{i:03}_name"),
                        ty: "s".to_owned(),
                        optional: false,
                    })
                    .collect(),
                variants: Vec::new(),
            }],
        };
        let err_2d = check_digest_ceiling(&oversized, false).unwrap_err();
        assert!(err_2d.contains("2D schema digest"), "{err_2d}");
        assert!(err_2d.contains(&MAX_DIGEST_BYTES.to_string()), "{err_2d}");
        let err_3d = check_digest_ceiling(&oversized, true).unwrap_err();
        assert!(err_3d.contains("3D schema digest"), "{err_3d}");
        assert!(
            err_3d.contains(&MAX_DIGEST_3D_BYTES.to_string()),
            "{err_3d}"
        );
    }
}
