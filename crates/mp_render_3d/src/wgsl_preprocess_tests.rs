use super::*;

#[test]
fn expands_diamond_includes_once_and_maps_lines() {
    let mut pp = WgslPreprocessor::new();
    pp.register("common.wgsl", "fn helper() -> f32 { return 1.0; }");
    pp.register("a.wgsl", "#include \"common.wgsl\"\nconst A = 1.0;");
    pp.register("b.wgsl", "#include \"common.wgsl\"\nconst B = 2.0;");
    let root = "#include \"a.wgsl\"\n#include \"b.wgsl\"\nfn main() -> f32 { return A + B; }";
    let res = pp.preprocess("root.wgsl", root).unwrap();
    assert_eq!(res.source.matches("fn helper").count(), 1);
    assert_eq!(
        res.source_map.resolve(1),
        Some(SourceLocation {
            file: "common.wgsl".into(),
            line: 1
        })
    );
    assert_eq!(
        res.source_map.resolve(2),
        Some(SourceLocation {
            file: "a.wgsl".into(),
            line: 2
        })
    );
    assert_eq!(
        res.source_map.resolve(3),
        Some(SourceLocation {
            file: "b.wgsl".into(),
            line: 2
        })
    );
    assert_eq!(
        res.source_map.resolve(4),
        Some(SourceLocation {
            file: "root.wgsl".into(),
            line: 3
        })
    );
    assert!(res.source_map.resolve(5).is_none());
}

#[test]
fn remaps_compiler_diagnostics_to_original_file_and_line() {
    let mut pp = WgslPreprocessor::new();
    pp.register("lib.wgsl", "fn ok() {}\nlet bad = unknown_sym;");
    let res = pp
        .preprocess("main.wgsl", "#include \"lib.wgsl\"\nfn end() {}")
        .unwrap();
    assert_eq!(
        res.source_map
            .remap_diagnostic("error at wgsl:2:11: unknown"),
        "error at lib.wgsl:2:11: unknown"
    );
    assert_eq!(
        res.source_map.remap_diagnostic("compile failed on line 3"),
        "compile failed on main.wgsl:2"
    );
    assert_eq!(
        res.source_map.remap_diagnostic("syntax error :2:5"),
        "syntax error lib.wgsl:2:5"
    );
}

#[test]
fn rejects_cycles_traversal_and_missing_modules() {
    let mut pp = WgslPreprocessor::new();
    pp.register("a.wgsl", "#include \"b.wgsl\"");
    pp.register("b.wgsl", "#include \"a.wgsl\"");
    assert!(matches!(
        pp.preprocess("root.wgsl", "#include \"a.wgsl\""),
        Err(PreprocessError::CyclicInclude { .. })
    ));
    assert!(matches!(
        pp.preprocess("root.wgsl", "#include \"../escape.wgsl\""),
        Err(PreprocessError::InvalidPath { .. })
    ));
    assert!(matches!(
        pp.preprocess("root.wgsl", "#include \"/abs.wgsl\""),
        Err(PreprocessError::InvalidPath { .. })
    ));
    assert!(matches!(
        pp.preprocess("root.wgsl", "#include \"dir\\\\file.wgsl\""),
        Err(PreprocessError::InvalidPath { .. })
    ));
    assert!(matches!(
        pp.preprocess("root.wgsl", "#include \"missing.wgsl\""),
        Err(PreprocessError::MissingModule { .. })
    ));
}
