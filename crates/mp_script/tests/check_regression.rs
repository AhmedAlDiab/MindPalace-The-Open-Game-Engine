//! Regression coverage for the Luau-aware script scanner.

use mp_script::check_script_source;

#[test]
fn scanner_ignores_comments_and_strings_but_catches_real_code() {
    let source = r#"--!strict
--[[ math.random() require("../long-comment") ]]
local a = --[=[ os.clock() require("../nested-comment") ]=] 1
local long = [[ math.random() os.time() require("../long-string") ]]
local nested = [=[ require("../level-string") dofile("x") ]=]
local quoted = "math.random() os.clock() require('../quoted')"
local e1 = "escaped \" math.random() \" still string"
local e2 = 'escaped \' require("../single") \' end'
local b = `math.random() {require("../interp")}`
local bad = math.random()
return { a, long, nested, quoted, e1, e2, b, bad }
"#;
    let diags = check_script_source("scanner.luau", source);
    let purity: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_PURITY")
        .collect();
    assert_eq!(purity.len(), 1);
    assert_eq!(purity[0].line, 10);
    let require: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_REQUIRE_ESCAPE")
        .collect();
    assert_eq!(require.len(), 1);
    assert_eq!(require[0].line, 9);
    assert!(!diags.iter().any(|d| d.code == "MP_SCRIPT_SYNTAX"));
}

#[test]
fn scanner_scans_backtick_interpolations_and_ignores_literal_text() {
    let source = r#"--!strict
local literal = `math.random() os.clock()`
local nested = `{({x = 1}).x + (function() return math.random() end)()}`
local escaped = `\{ math.random() \}`
local brace = `{ ({a = {b = os.time()}}).a.b }`
local quoted = `{"math.random()"}`
local commented = `{ --[[ os.clock() ]] math.random() }`
local req = `{require("../interp")}`
return { literal, nested, escaped, brace, quoted, commented, req }
"#;
    let diags = check_script_source("backticks.luau", source);
    let purity: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_PURITY")
        .map(|d| d.line)
        .collect();
    assert_eq!(purity, vec![3, 5, 7]);
    let requires: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_REQUIRE_ESCAPE")
        .collect();
    assert_eq!(requires.len(), 1);
    assert_eq!(requires[0].line, 8);
    assert!(!diags.iter().any(|d| d.code == "MP_SCRIPT_SYNTAX"));
}

#[test]
fn scanner_catches_multiline_and_comment_separated_requires() {
    let source = r#"--!strict
local s = require(
  "../secret"
)
local t = require( --[=[ hidden
  nested ]=]
  "../commented"
)
local safe = require("safe")
return { s, t, safe }
"#;
    let diags = check_script_source("multiline_require.luau", source);
    let requires: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_REQUIRE_ESCAPE")
        .map(|d| d.line)
        .collect();
    assert_eq!(requires, vec![3, 7]);
    assert!(!diags.iter().any(|d| d.code == "MP_SCRIPT_PURITY"));
    assert!(!diags.iter().any(|d| d.code == "MP_SCRIPT_SYNTAX"));
}

#[test]
fn scanner_reports_real_code_lines_after_long_tokens() {
    let source = r#"--!strict
--[==[
require("../comment")
os.clock()
]==]
local long = [==[
require("../string")
math.random()
]==]
local safe = require("safe")
local bad = require( "../escape" )
local clock = os.date()
return { long, safe, bad, clock }
"#;
    let diags = check_script_source("lines.luau", source);
    let require: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_REQUIRE_ESCAPE")
        .collect();
    assert_eq!(require.len(), 1);
    assert_eq!(require[0].line, 11);
    let purity: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "MP_SCRIPT_PURITY")
        .collect();
    assert_eq!(purity.len(), 1);
    assert_eq!(purity[0].line, 12);
    assert!(!diags.iter().any(|d| d.code == "MP_SCRIPT_SYNTAX"));
}
