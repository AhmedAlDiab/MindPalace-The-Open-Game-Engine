use mp_platform::MessageId;

#[test]
fn every_ad_message_matches_java_and_has_unique_id() {
    let rust = include_str!("../src/services.rs");
    let java = include_str!("../../mp_cli/templates/android/app/src/main/java/EventIds.java");
    let example = include_str!(
        "../../../examples/m2_arcade/android/app/src/main/java/com/mindpalace/m2/EventIds.java"
    );
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0;
    for line in rust
        .lines()
        .filter(|line| line.trim().starts_with("pub const "))
    {
        let line = line.trim().strip_prefix("pub const ").unwrap();
        let Some((name, rest)) = line.split_once(": Self = Self(0x") else {
            continue;
        };
        if !(name.starts_with("AD_") || name.starts_with("CONSENT_") || name == "BANNER_EVENT") {
            continue;
        }
        let hex = rest.split(')').next().unwrap();
        let raw = u16::from_str_radix(hex, 16).unwrap();
        assert!(ids.insert(raw), "duplicate ad wire id: {name}");
        assert_eq!(MessageId::from_raw(raw), Some(MessageId(raw)));
        let declaration = format!("public static final int {name} = 0x{hex};");
        assert!(java.contains(&declaration), "template mismatch: {name}");
        assert!(example.contains(&declaration), "example mismatch: {name}");
        count += 1;
    }
    assert_eq!(count, 21);
}
