//! Unit tests for `StringTable`, CLDR Arabic plurals, and `pseudolocalize`.

use super::*;

#[test]
fn arabic_cldr_six_categories_are_exact() {
    assert_eq!(plural_category("ar", 0), PluralCategory::Zero);
    assert_eq!(plural_category("ar", 1), PluralCategory::One);
    assert_eq!(plural_category("ar", 2), PluralCategory::Two);
    assert_eq!(plural_category("ar-EG", 3), PluralCategory::Few);
    assert_eq!(plural_category("ar-SA", 10), PluralCategory::Few);
    assert_eq!(plural_category("ar", 11), PluralCategory::Many);
    assert_eq!(plural_category("ar", 99), PluralCategory::Many);
    assert_eq!(plural_category("ar", 100), PluralCategory::Other);
    assert_eq!(plural_category("ar", 102), PluralCategory::Other);
    assert_eq!(plural_category("ar", 103), PluralCategory::Few);
    assert_eq!(plural_category("ar", 111), PluralCategory::Many);
}

#[test]
fn english_plural_rules_and_string_table_lookup() {
    assert_eq!(plural_category("en", 0), PluralCategory::Other);
    assert_eq!(plural_category("en", 1), PluralCategory::One);
    assert_eq!(plural_category("en", 2), PluralCategory::Other);

    let en = StringTable::from_json(
        "en",
        r#"{
            "play": "Play",
            "coins": { "one": "{n} coin", "other": "{n} coins" },
            "quit": "Quit"
        }"#,
    )
    .expect("valid en table");
    assert_eq!(en.locale(), "en");
    assert_eq!(en.tr("play"), "Play");
    assert_eq!(en.tr("missing"), "missing");
    assert_eq!(en.tr_plural("coins", 1), "{n} coin");
    assert_eq!(en.tr_plural("coins", 5), "{n} coins");

    let ar = StringTable::from_json(
        "ar",
        r#"{
            "play": "العب",
            "coins": { "zero": "لا عملات", "one": "عملة واحدة", "other": "{n} عملة" }
        }"#,
    )
    .expect("valid ar table");
    assert_eq!(ar.tr_plural("coins", 0), "لا عملات");
    assert_eq!(ar.tr_plural("coins", 1), "عملة واحدة");
    assert_eq!(ar.missing_keys(&en), vec!["quit".to_string()]);
}

#[test]
fn pseudolocalize_expands_and_preserves_placeholders() {
    let out = pseudolocalize("Hello {player_name}!");
    assert!(out.starts_with('[') && out.ends_with(']'));
    assert!(out.contains("{player_name}"));
    assert!(out.chars().count() > "Hello {player_name}!".chars().count());
    assert_eq!(out, pseudolocalize("Hello {player_name}!"));
}
