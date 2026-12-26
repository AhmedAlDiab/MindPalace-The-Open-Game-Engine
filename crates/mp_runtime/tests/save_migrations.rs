//! Corpus tests for declarative forward-only `VersionedSave` migrations.

use mp_runtime::save::{
    MAX_MIGRATION_HOPS, MigrationError, MigrationStep, MigrationTable, SaveError, VersionedSave,
};
use mp_runtime::storage::MemoryStorage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SaveV3 {
    score: u32,
    tier: String,
    flags: Vec<String>,
}

fn migrate_v1_to_v2(mut v: Value) -> Result<Value, String> {
    let obj = v.as_object_mut().ok_or("v1 save must be an object")?;
    let points = obj.remove("points").ok_or("missing v1 field 'points'")?;
    obj.insert("score".into(), points);
    obj.insert("tier".into(), json!("bronze"));
    Ok(v)
}

fn migrate_v2_to_v3(mut v: Value) -> Result<Value, String> {
    let obj = v.as_object_mut().ok_or("v2 save must be an object")?;
    obj.insert("flags".into(), json!(["migrated"]));
    Ok(v)
}

fn identity(v: Value) -> Result<Value, String> {
    Ok(v)
}

fn failing(_: Value) -> Result<Value, String> {
    Err("corrupt field".into())
}

const V1_TO_V3: &[MigrationStep] = &[
    MigrationStep {
        from: 1,
        to: 2,
        apply: migrate_v1_to_v2,
    },
    MigrationStep {
        from: 2,
        to: 3,
        apply: migrate_v2_to_v3,
    },
];

#[test]
fn migrates_v1_v2_and_v3_corpus_deterministically() {
    let table = MigrationTable::new(V1_TO_V3);
    table.validate_chain(1, 3).expect("complete v1..v3 chain");

    let v1 = r#"{"version":1,"data":{"points":120}}"#;
    let v2 = r#"{"version":2,"data":{"score":250,"tier":"silver"}}"#;
    let v3 = r#"{"version":3,"data":{"score":900,"tier":"gold","flags":["legacy"]}}"#;

    let r1 = VersionedSave::<SaveV3>::from_json_migrated(v1, 3, &table).unwrap();
    let r1_repeat = VersionedSave::<SaveV3>::from_json_migrated(v1, 3, &table).unwrap();
    assert_eq!(r1, r1_repeat);
    assert_eq!(
        r1,
        SaveV3 {
            score: 120,
            tier: "bronze".into(),
            flags: vec!["migrated".into()],
        }
    );

    let r2 = VersionedSave::<SaveV3>::from_json_migrated(v2, 3, &table).unwrap();
    assert_eq!(
        r2,
        SaveV3 {
            score: 250,
            tier: "silver".into(),
            flags: vec!["migrated".into()],
        }
    );

    let r3 = VersionedSave::<SaveV3>::from_bytes_migrated(v3.as_bytes(), 3, &table).unwrap();
    assert_eq!(
        r3,
        SaveV3 {
            score: 900,
            tier: "gold".into(),
            flags: vec!["legacy".into()],
        }
    );

    let mut storage = MemoryStorage::new();
    storage.set("slot1", v1.as_bytes()).unwrap();
    assert_eq!(
        storage
            .load_versioned_migrated::<SaveV3>("slot1", 3, &table)
            .unwrap(),
        r1
    );
}

#[test]
fn rejects_cycles_duplicates_gaps_downgrades_and_excess_hops() {
    let cycle = [MigrationStep {
        from: 2,
        to: 2,
        apply: identity,
    }];
    assert!(matches!(
        MigrationTable::new(&cycle).validate(),
        Err(MigrationError::InvalidStep { from: 2, to: 2 })
    ));

    let dup = [
        MigrationStep {
            from: 1,
            to: 2,
            apply: identity,
        },
        MigrationStep {
            from: 1,
            to: 3,
            apply: identity,
        },
    ];
    assert!(matches!(
        MigrationTable::new(&dup).validate(),
        Err(MigrationError::DuplicateFrom(1))
    ));

    let gap = [MigrationStep {
        from: 1,
        to: 2,
        apply: identity,
    }];
    let gap_table = MigrationTable::new(&gap);
    assert!(matches!(
        gap_table.validate_chain(1, 3),
        Err(MigrationError::NoPath { from: 2, target: 3 })
    ));
    let v1 = r#"{"version":1,"data":{}}"#;
    assert!(matches!(
        VersionedSave::<Value>::from_json_migrated(v1, 3, &gap_table),
        Err(SaveError::Migration(MigrationError::MissingStep {
            from: 2,
            target: 3,
            ..
        }))
    ));

    let v4 = r#"{"version":4,"data":{"score":1,"tier":"x","flags":[]}}"#;
    assert!(matches!(
        VersionedSave::<SaveV3>::from_json_migrated(v4, 3, &MigrationTable::new(V1_TO_V3)),
        Err(SaveError::Migration(MigrationError::NewerThanBuild {
            found: 4,
            target: 3,
            ..
        }))
    ));

    let too_many: Vec<MigrationStep> = (0..(MAX_MIGRATION_HOPS as u32 + 1))
        .map(|i| MigrationStep {
            from: i,
            to: i + 1,
            apply: identity,
        })
        .collect();
    assert!(matches!(
        MigrationTable::new(&too_many).validate(),
        Err(MigrationError::TooManyHops {
            max: MAX_MIGRATION_HOPS
        })
    ));

    let bad_transform = [MigrationStep {
        from: 1,
        to: 2,
        apply: failing,
    }];
    assert!(matches!(
        VersionedSave::<Value>::from_json_migrated(v1, 2, &MigrationTable::new(&bad_transform)),
        Err(SaveError::Migration(MigrationError::TransformFailed {
            from: 1,
            to: 2,
            ..
        }))
    ));
}
