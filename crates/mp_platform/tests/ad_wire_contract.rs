use mp_platform::MessageId;
use std::collections::{BTreeMap, BTreeSet};

fn constants(source: &str, prefix: &str, separator: &str) -> BTreeMap<String, u16> {
    let mut result = BTreeMap::new();
    for line in source.lines() {
        let Some(line) = line.trim().strip_prefix(prefix) else {
            continue;
        };
        let Some((name, value)) = line.split_once(separator) else {
            continue;
        };
        let hex: String = value.chars().take_while(char::is_ascii_hexdigit).collect();
        let raw = u16::from_str_radix(&hex, 16).unwrap();
        assert!(
            result.insert(name.to_owned(), raw).is_none(),
            "duplicate constant {name}"
        );
    }
    assert_eq!(
        result.values().copied().collect::<BTreeSet<_>>().len(),
        result.len(),
        "duplicate wire value"
    );
    result
}

#[test]
fn every_message_matches_java_bidirectionally_and_decodes_exactly() {
    let rust = constants(
        include_str!("../src/services.rs"),
        "pub const ",
        ": Self = Self(0x",
    );
    for java in [
        include_str!("../../mp_cli/templates/android/app/src/main/java/EventIds.java"),
        include_str!(
            "../../../examples/m2_arcade/android/app/src/main/java/com/mindpalace/m2/EventIds.java"
        ),
    ] {
        assert_eq!(rust, constants(java, "public static final int ", " = 0x"));
    }
    let assigned: BTreeSet<_> = rust.values().copied().collect();
    for raw in 0..=u16::MAX {
        assert_eq!(
            MessageId::from_raw(raw),
            assigned.contains(&raw).then_some(MessageId(raw)),
            "wire id {raw:#06x}"
        );
    }
    assert_eq!(rust.len(), 56);
}
