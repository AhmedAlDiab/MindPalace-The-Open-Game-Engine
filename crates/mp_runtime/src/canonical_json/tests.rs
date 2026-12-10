use super::*;
use serde::Serialize;

#[derive(Serialize)]
struct Sample {
    name: &'static str,
    value: f32,
    nested: Vec<Option<f64>>,
}

#[test]
fn finite_values_match_serde_json() {
    let sample = Sample {
        name: "ok",
        value: 0.5,
        nested: vec![Some(0.0), None],
    };
    assert_eq!(
        to_value(&sample).unwrap(),
        serde_json::to_value(&sample).unwrap()
    );
}

#[test]
fn non_finite_floats_stay_distinct_from_null() {
    for (value, tag) in [
        (f32::NAN, "NaN"),
        (f32::INFINITY, "Infinity"),
        (f32::NEG_INFINITY, "-Infinity"),
    ] {
        let sample = Sample {
            name: "bad",
            value,
            nested: vec![Some(value as f64)],
        };
        let json = to_value(&sample).unwrap();
        assert_eq!(json["value"], Value::String(tag.to_owned()));
        assert_eq!(json["nested"][0], Value::String(tag.to_owned()));
    }

    let nan = to_value(&f32::NAN).unwrap();
    let null: Option<f32> = None;
    assert_ne!(nan, to_value(&null).unwrap());
    assert_ne!(nan, to_value(&0.0f32).unwrap());
}

#[test]
fn tuples_variants_and_maps_round_trip() {
    #[derive(Serialize)]
    enum Shape {
        Round([f32; 2]),
        Square { side: f32 },
        Point,
    }

    let value = to_value(&(1u8, Shape::Round([f32::NAN, 2.0]))).unwrap();
    assert_eq!(value[0], Value::from(1u8));
    assert_eq!(value[1]["Round"][0], Value::String("NaN".to_owned()));

    let value = to_value(&Shape::Square {
        side: f32::INFINITY,
    })
    .unwrap();
    assert_eq!(
        value["Square"]["side"],
        Value::String("Infinity".to_owned())
    );

    assert_eq!(
        to_value(&Shape::Point).unwrap(),
        Value::String("Point".to_owned())
    );

    let map = std::collections::BTreeMap::from([(7u32, f32::NEG_INFINITY)]);
    let value = to_value(&map).unwrap();
    assert_eq!(value["7"], Value::String("-Infinity".to_owned()));
}
