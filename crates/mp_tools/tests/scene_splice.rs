use mp_tools::scene_patch::splice_document;
use serde_json::json;

#[test]
fn scalar_edits_preserve_unicode_escapes_number_spelling_order_and_newlines() {
    let source = "{\r\n  \"z\": [1e2, \"hé\\\"llo\"],\r\n  \"a\": 1.00\r\n}\r\n";
    let candidate = json!({"a": 2, "z": [100, "hé\"llo"]});
    assert_eq!(
        splice_document(source, &candidate).unwrap(),
        source.replace("1.00", "2")
    );
}

#[test]
fn structural_changes_rewrite_only_the_smallest_container() {
    let source = "{ \"z\": { \"x\": 1 },\r\n  \"a\": [1, 2], \"tail\": true }\r\n";
    let candidate = json!({"z": {"x": 1, "y": 2}, "a": [2], "tail": true});
    let edited = splice_document(source, &candidate).unwrap();
    assert_eq!(
        edited,
        "{ \"z\": {\"x\":1,\"y\":2},\r\n  \"a\": [2], \"tail\": true }\r\n"
    );
}

#[test]
fn duplicate_keys_fail_closed_instead_of_guessing_a_span() {
    assert!(splice_document("{\"x\":1,\"x\":2}", &json!({"x":3})).is_err());
}
