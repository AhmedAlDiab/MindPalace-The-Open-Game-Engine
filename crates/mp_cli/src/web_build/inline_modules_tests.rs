//! Leaf-module producer/validator regressions; browser boot is verified separately.
use super::*;
const KEY: &str = "snippets/mindpalace-web-604a7da6205d5550/inline0.js";
const AUDIO: &[u8] =
    b"export class WebAudioBridge {\n  constructor() { this.context = null; }\n}\n";
fn staged() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([(KEY.to_owned(), AUDIO.to_vec())])
}
fn bundled(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    BTreeMap::from_iter(files.iter().map(|(k, v)| (k.clone(), encode_base64(v))))
}
fn declaration(specifier: &str) -> String {
    format!("import {{ WebAudioBridge }} from '{specifier}';\n")
}
#[test]
fn rewrites_named_bindgen_snippet_import() {
    let files = staged();
    let glue = format!(
        "{}const scope = WebAudioBridge;\nexport {{ WebAudioBridge as Audio }} from \"./{KEY}\";\n",
        declaration(&format!("./{KEY}"))
    );
    let rewritten = rewrite_glue(&glue, &files).unwrap();
    let uri = format!("{PREFIX}{}", encode_base64(AUDIO));
    assert_eq!(rewritten, glue.replace(&format!("./{KEY}"), &uri));
    let ranges = references(&rewritten, false).unwrap();
    assert_eq!(ranges.len(), 2);
    for range in ranges {
        let payload = rewritten[range].strip_prefix(PREFIX).unwrap();
        assert_eq!(decode_base64(payload).unwrap(), AUDIO);
    }
    assert!(validate_glue(&rewritten, &bundled(&files)).is_ok());
    assert_eq!(files[KEY], AUDIO);
    let aliases = format!("import {{ WebAudioBridge as Audio, }} from './{KEY}';");
    let aliases = rewrite_glue(&aliases, &files).unwrap();
    assert!(aliases.contains(" as Audio, }"));
}

#[test]
fn preserves_non_module_javascript() {
    let glue = r#"// import { ignored } from 'external'; https://attribution.invalid
/* export * from 'also ignored'; */
const a = "import('ignored')";
const b = 'export { ignored } from "ignored";';
const re = /import\(['"/][^\]]*export/g;
const template = `import('ignored') ${typeof a} ${`nested ${import.meta.url}`}`;
const quotient = 16 / 4; function ratio() { return 16 / 4; }
const another = quotient / 2 / 2; if(ok)16/4; else value/2;
const obj = { value: 1 }; obj.import('ordinary method'); obj.else / 2; label: /a/;
export { a as local };
export const base = import.meta.url;
export default function init() { return /import\(/.test(a); }
//# sourceMappingURL=glue.js.map
"#;
    assert_eq!(rewrite_glue(glue, &staged()).unwrap(), glue);
    assert!(validate_glue(glue, &BTreeMap::new()).is_ok());
}

#[test]
fn rejects_unsafe_or_unsupported_module_specifiers() {
    let files = staged();
    for specifier in [
        "./snippets/missing.js",
        "./snippets/../escape.js",
        "./snippets//inline0.js",
        "./snippets/./inline0.js",
        "./snippets/inline0.js?query",
        "./snippets/inline0.js#fragment",
        "./snippets/%69nline0.js",
        "./snippets/back\\slash.js",
        "./snippets/é.js",
        "./snippets/file.css",
        "/snippets/inline0.js",
        "//host.invalid/inline0.js",
        "https://host.invalid/inline0.js",
        "bare-module",
        "data:text/javascript;base64,ZXhwb3J0IHt9Ow==",
        "blob:unbound",
    ] {
        assert!(
            rewrite_glue(&declaration(specifier), &files).is_err(),
            "{specifier}"
        );
    }
    for glue in [
        "import('dynamic');",
        "const t = `${import('dynamic')}`;",
        "const t = `${`nested ${import('dynamic')}`}`;",
        "import 'side-effect';",
        "import Default from './snippets/x.js';",
        "import * as all from './snippets/x.js';",
        "export * from './snippets/x.js';",
        "import { a b } from './snippets/x.js';",
        "import { a as } from './snippets/x.js';",
        "import { a } from './snippets/x.js' with { type: 'json' };",
        "import { a } from './snippets/x.js' assert { type: 'json' };",
        "import { a } from './snippets/x.js'",
        "import { a } from './snippets/x.js;",
        "/* unterminated",
        "const t = `unterminated ${a};",
        "if (true) /ambiguous/.test('x');",
        "function nested() { import { a } from './snippets/x.js'; }",
        "imp\\u006frt('escaped keyword');",
    ] {
        assert!(rewrite_glue(glue, &files).is_err(), "{glue}");
    }
    let glue = declaration(&format!("./{KEY}"));
    for source in [
        b"import { x } from './another.js';".as_slice(),
        b"export { x } from './another.js';",
        b"export * from './another.js';",
        b"const t = `${import('./another.js')}`;",
        b"\xff",
    ] {
        let files = BTreeMap::from([(KEY.to_owned(), source.to_vec())]);
        assert!(rewrite_glue(&glue, &files).is_err());
    }
    let mut duplicate = files.clone();
    duplicate.insert("snippets/duplicate.js".into(), AUDIO.to_vec());
    let both = format!("{glue}{}", declaration("./snippets/duplicate.js"));
    assert!(rewrite_glue(&both, &duplicate).is_err());
    assert!(rewrite_glue(&glue, &duplicate).is_err());
    let inline = declaration(&format!("{PREFIX}{}", encode_base64(AUDIO)));
    assert!(validate_glue(&inline, &bundled(&duplicate)).is_err());
    assert_eq!(rewrite_glue("", &duplicate).unwrap(), "");
    assert!(validate_glue("", &bundled(&duplicate)).is_ok());
    assert!(rewrite_glue(&format!("{glue}{glue}"), &files).is_ok());
}
#[test]
fn inline_module_rewrite_is_deterministic() {
    let glue = declaration(&format!("./{KEY}"));
    let mut first = staged();
    first.insert("unrelated.bin".into(), vec![0, 1, 2]);
    first.insert("assets/same.bin".into(), AUDIO.to_vec());
    first.insert("snippets/unrelated-a.js".into(), vec![0, 1, 2]);
    first.insert("snippets/unrelated-b.js".into(), vec![0, 1, 2]);
    let mut second = BTreeMap::from([("unrelated.bin".into(), vec![0, 1, 2])]);
    second.insert(KEY.into(), AUDIO.to_vec());
    assert_eq!(rewrite_glue(&glue, &first), rewrite_glue(&glue, &second));
    assert!(!rewrite_glue(&glue, &first).unwrap().contains(KEY));
    let rewritten = rewrite_glue(&glue, &first).unwrap();
    assert!(validate_glue(&rewritten, &bundled(&first)).is_ok());
    for source in ["", "export const x = 1;\n", "// import('not code')\n"] {
        let rewritten = rewrite_glue(source, &first).unwrap();
        assert_eq!(rewritten.as_bytes(), source.as_bytes());
    }
}
#[test]
fn validation_rejects_unbound_inline_modules() {
    let files = staged();
    let glue = declaration(&format!("./{KEY}"));
    let rewritten = rewrite_glue(&glue, &files).unwrap();
    let map = bundled(&files);
    assert!(validate_glue(&rewritten, &map).is_ok());
    assert!(validate_glue(&glue, &map).is_err());
    assert!(validate_glue(&rewritten, &BTreeMap::new()).is_err());
    let wrong_type = rewritten.replace(PREFIX, "data:application/javascript;base64,");
    assert!(validate_glue(&wrong_type, &map).is_err());
    assert!(validate_glue(&rewritten.replace("base64,", "base64,AAAA"), &map).is_err());
    assert!(validate_glue("import('data:text/javascript;base64,');", &map).is_err());
    for source in [
        "export const url = 'https://forbidden.invalid';",
        "export const wasi = 'wasi_snapshot_preview1';",
        "import { nested } from './nested.js';",
    ] {
        let payload = encode_base64(source.as_bytes());
        let map = BTreeMap::from([(KEY.to_owned(), payload.clone())]);
        let malicious = declaration(&format!("{PREFIX}{payload}"));
        assert!(validate_glue(&malicious, &map).is_err());
        let files = BTreeMap::from([(KEY.to_owned(), source.as_bytes().to_vec())]);
        assert!(rewrite_glue(&glue, &files).is_err());
    }
    for payload in ["Zg==AAAA", "Zh==", "Zg= =", "====", "/w=="] {
        let map = BTreeMap::from([(KEY.to_owned(), payload.to_owned())]);
        assert!(validate_glue(&declaration(&format!("{PREFIX}{payload}")), &map).is_err());
    }
}
#[test]
fn line_comments_end_at_all_ecmascript_terminators() {
    let files = staged();
    let map = bundled(&files);
    let relative = declaration(&format!("./{KEY}"));
    let inline = declaration(&format!("{PREFIX}{}", map[KEY]));
    for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        for prefix in [
            "// attribution é",
            "// attribution é\nconst n = 1.",
            "const n = 1.",
        ] {
            let glue = format!("{prefix}{end}{relative}");
            assert!(validate_glue(&glue, &map).is_err());
            let expected = format!("{prefix}{end}{inline}");
            assert_eq!(rewrite_glue(&glue, &files).unwrap(), expected);
            assert!(validate_glue(&expected, &map).is_ok());
            for tail in [
                "import('./another.js');",
                "import { x } from 'https://forbidden.invalid';",
            ] {
                let hidden = format!("{prefix}{end}{tail}");
                assert!(rewrite_glue(&hidden, &files).is_err(), "{hidden:?}");
                assert!(validate_glue(&hidden, &map).is_err(), "{hidden:?}");
            }
        }
    }
    assert_eq!(rewrite_glue("// EOF é", &files).unwrap(), "// EOF é");
    assert!(validate_glue("// EOF é", &map).is_ok());
}
#[test]
fn spread_dynamic_import_is_not_member_access() {
    for glue in [
        "const n = 1.\nimport('./another.js');",
        "const n = 1.\nimport { x } from 'https://forbidden.invalid';",
        "const x = {...import('./another.js')};",
        "const y = [... /* comment */ import('./another.js')];",
        "const z = { ... \n /* comment */ import('./another.js') };",
    ] {
        assert!(rewrite_glue(glue, &staged()).is_err());
        assert!(validate_glue(glue, &BTreeMap::new()).is_err());
    }
    for glue in [
        "obj?.import('x'); 1..import('x'); .1.import('x'); 1_0.5e+2.import('x');",
        "0x1.import('x'); 0b1n.import('x'); 0o7.import('x'); 1n.import('x');",
        "obj.import('ordinary'); obj. /* comment */ import('ordinary');",
        "const x = [...obj.import('ordinary')]; const y = import.meta.url;",
        "const x = [... /import/.exec('import')]; // import('ignored')",
    ] {
        assert_eq!(rewrite_glue(glue, &staged()).unwrap(), glue);
        assert!(validate_glue(glue, &BTreeMap::new()).is_ok());
    }
}
#[test]
fn leaf_modules_reject_hidden_imports() {
    let regex = "export const helper = /'/g; // https://example.org/license";
    let decimal = "const n = 1.";
    let fetch = "fetch('https://forbidden.invalid');";
    let nested = "const s = `outer ${`inner`}`; // https://a.invalid \"//ignored\" '//ignored'";
    let statement = "let b=2,g=1;if(false){}else /a//b/g;fetch('https://evil.example/x');";
    assert_eq!(strip_lexed_comments(statement), statement);
    for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        for (prefix, tail) in [
            (regex, ""),
            (nested, ""),
            (statement, "export const helper = 1;"),
            ("const path = 'assets/a//b';", ""),
            ("// leaf", "const s = `outer ${`https://example.invalid`}`;"),
            ("// leaf", "fetch(\"//forbidden.invalid\");"),
            ("// leaf", "fetch('//forbidden.invalid');"),
            (regex, fetch),
            ("// leaf", fetch),
            ("// leaf", "import('./another.js');"),
            (decimal, "import('./another.js');"),
            (decimal, "import { x } from './another.js';"),
            (decimal, "import { x } from 'https://forbidden.invalid';"),
            (decimal, fetch),
            ("", "const x = {...import('./another.js')};"),
            ("", "const y = [... /* comment */ import('./another.js')];"),
        ] {
            let source = format!("{prefix}{end}{tail}");
            let files = BTreeMap::from([(KEY.to_owned(), source.as_bytes().to_vec())]);
            let map = bundled(&files);
            let inline = declaration(&format!("{PREFIX}{}", map[KEY]));
            let result = rewrite_glue(&declaration(&format!("./{KEY}")), &files);
            let validation = validate_glue(&inline, &map);
            if tail.is_empty() {
                assert!(validation.is_ok(), "{source:?}");
                assert_eq!(result.unwrap(), inline);
                assert_eq!(decode_base64(&map[KEY]).unwrap(), source.as_bytes());
                assert_eq!(files[KEY], source.as_bytes());
            } else {
                assert!(validation.is_err(), "{source:?}");
                assert!(result.is_err(), "{source:?}");
            }
        }
    }
}
#[test]
fn validation_reuses_distinct_payloads_across_references() {
    let mut files = staged();
    files.insert("snippets/second.js".into(), b"export const b = 2;".to_vec());
    files.insert("snippets/third.js".into(), b"export const c = 3;".to_vec());
    let glue: String = files
        .keys()
        .map(|k| declaration(&format!("./{k}")))
        .collect();
    let rewritten = rewrite_glue(&glue.repeat(128), &files).unwrap();
    let mut map = bundled(&files);
    for i in 0..256 {
        map.insert(format!("assets/unrelated-{i}.bin"), "!!!!".into());
    }
    assert!(validate_glue(&rewritten, &map).is_ok());
    let mut missing = map.clone();
    missing.remove(KEY);
    assert!(validate_glue(&rewritten, &missing).is_err());
    missing.insert(KEY.into(), encode_base64(b"export const different = 1;"));
    assert!(validate_glue(&rewritten, &missing).is_err());
    map.insert("assets/same.bin".into(), map[KEY].clone());
    assert!(validate_glue(&rewritten, &map).is_ok());
    map.insert("snippets/duplicate.js".into(), map[KEY].clone());
    assert!(validate_glue(&rewritten, &map).is_err());
}
