//! Token-stream Luau AST/span extractor with graceful lexer fallback for `mp graph`.

use std::collections::BTreeMap;

use mp_script::sandbox::validate_require_path;
use serde_json::json;

use crate::graph_command::data_extract::FileExtract;
use crate::graph_command::luau_extract_helpers::{
    TokKind, first_str_arg, in_loop_header, is_expr_prefix, leading_mode_directive, parse_call,
    parse_fn_name, tokenize,
};
use crate::graph_command::model::{GraphDiagnostic, GraphNode, NodeSpan, code_edge};
use crate::graph_command::scan::{ScannedFile, normalize_lf};

#[derive(Clone, Debug)]
enum Block {
    Fn(usize),
    Other,
    Repeat,
}

/// Extract Luau functions, spans, directives, imports, calls, and cross-language edges.
pub(crate) fn extract_luau(file: &ScannedFile, out: &mut FileExtract) -> bool {
    let rel = file.rel_path.as_str();
    let Ok(raw) = std::fs::read(&file.abs_path) else {
        push_err(rel, "could not read Luau source", out);
        return false;
    };
    let lf = normalize_lf(&raw);
    let Ok(text) = std::str::from_utf8(&lf) else {
        push_err(rel, "non-UTF-8 Luau source", out);
        return false;
    };
    extract_luau_text(rel, text, out)
}

/// Extract Luau graph records from already LF-normalized source text.
pub(crate) fn extract_luau_text(rel: &str, text: &str, out: &mut FileExtract) -> bool {
    let file_id = format!("file:{rel}");
    if let Some((mode, line)) = leading_mode_directive(text) {
        out.edges.push(code_edge(
            "decorates",
            file_id.clone(),
            None,
            format!("--!{mode}"),
            "ast",
            "verified",
            rel,
            line,
            1,
        ));
    }
    let (toks, mut parse_err) = tokenize(text);
    let mut blocks: Vec<Block> = Vec::new();
    let mut seen_ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut fn_nodes: Vec<GraphNode> = Vec::new();
    let mut raw_edges = Vec::new();
    let mut i = 0usize;

    while i < toks.len() {
        let t = &toks[i];
        match t.kind {
            TokKind::Ident("function") => {
                let is_local = i > 0 && toks[i - 1].kind == TokKind::Ident("local");
                let (name, after_name) = parse_fn_name(&toks, i + 1);
                if name.is_empty() && !is_local && !is_expr_prefix(&toks, i) {
                    if parse_err.is_none() {
                        parse_err = Some((t.line, "malformed function header".to_owned()));
                    }
                    blocks.push(Block::Other);
                } else if !name.is_empty() {
                    let count = seen_ids.entry(name.clone()).or_insert(0);
                    *count += 1;
                    let id = if *count == 1 {
                        format!("fn:{rel}#{name}")
                    } else {
                        format!("fn:{rel}#{name}#{count}")
                    };
                    let idx = fn_nodes.len();
                    fn_nodes.push(GraphNode {
                        id: id.clone(),
                        kind: "function".to_owned(),
                        name,
                        file: Some(rel.to_owned()),
                        span: Some(NodeSpan {
                            start_line: t.line,
                            end_line: t.line,
                            start_col: t.col,
                            end_col: t.col,
                        }),
                        meta: BTreeMap::from([("lang".to_owned(), json!("luau"))]),
                    });
                    raw_edges.push(code_edge(
                        "contains",
                        file_id.clone(),
                        Some(id.clone()),
                        id,
                        "ast",
                        "verified",
                        rel,
                        t.line,
                        t.col,
                    ));
                    blocks.push(Block::Fn(idx));
                    i = after_name;
                    continue;
                } else {
                    blocks.push(Block::Other);
                }
            }
            TokKind::Ident("if") if !is_expr_prefix(&toks, i) => blocks.push(Block::Other),
            TokKind::Ident("for" | "while") => blocks.push(Block::Other),
            TokKind::Ident("do") if !in_loop_header(&toks, i) => blocks.push(Block::Other),
            TokKind::Ident("repeat") => blocks.push(Block::Repeat),
            TokKind::Ident("until") => {
                if let Some(pos) = blocks.iter().rposition(|b| matches!(b, Block::Repeat)) {
                    blocks.remove(pos);
                } else if parse_err.is_none() {
                    parse_err = Some((t.line, "unmatched `until`".to_owned()));
                }
            }
            TokKind::Ident("end") => match blocks.pop() {
                Some(Block::Fn(idx)) => {
                    if let Some(sp) = &mut fn_nodes[idx].span {
                        sp.end_line = t.line;
                        sp.end_col = t.col + 3;
                    }
                }
                Some(_) => {}
                None if parse_err.is_none() => {
                    parse_err = Some((t.line, "unmatched `end`".to_owned()));
                }
                None => {}
            },
            TokKind::Ident(ident) => {
                if let Some((callee, arg_idx, l, c)) = parse_call(&toks, i, ident) {
                    let owner = current_fn(&blocks, &fn_nodes, &file_id);
                    record_call(
                        rel,
                        &file_id,
                        owner,
                        callee,
                        first_str_arg(&toks, arg_idx),
                        l,
                        c,
                        &mut raw_edges,
                    );
                }
            }
            _ => {}
        }
        i += 1;
    }

    if !blocks.is_empty() && parse_err.is_none() {
        let last_line = toks.last().map_or(1, |t| t.line);
        parse_err = Some((last_line, "unclosed block(s) before EOF".to_owned()));
    }

    out.nodes.extend(fn_nodes);
    if let Some((line, msg)) = parse_err {
        push_err(rel, &format!("line {line}: {msg}"), out);
        for mut edge in raw_edges {
            if edge.kind != "contains" {
                edge.origin = "lexer".to_owned();
                edge.confidence = "unknown".to_owned();
                edge.to = None;
            }
            out.edges.push(edge);
        }
        return false;
    }
    out.edges.extend(raw_edges);
    true
}

#[allow(clippy::too_many_arguments)]
fn record_call(
    rel: &str,
    file_id: &str,
    owner: String,
    callee: String,
    lit: Option<String>,
    l: u32,
    c: u32,
    raw_edges: &mut Vec<crate::graph_command::model::GraphEdge>,
) {
    if callee == "require" {
        if let Some(req) = lit {
            let target = match validate_require_path(&req) {
                Ok(norm) => {
                    let clean = norm
                        .split('/')
                        .filter(|s| *s != ".")
                        .collect::<Vec<_>>()
                        .join("/");
                    format!("scripts/{clean}")
                }
                Err(_) => req,
            };
            raw_edges.push(code_edge(
                "imports",
                file_id.to_owned(),
                None,
                target,
                "ast",
                "inferred",
                rel,
                l,
                c,
            ));
        }
        return;
    }
    raw_edges.push(code_edge(
        "calls",
        owner.clone(),
        None,
        callee.clone(),
        "ast",
        "inferred",
        rel,
        l,
        c,
    ));
    if let Some(arg) = lit {
        if matches!(
            callee.as_str(),
            "mp.spawn" | "mp.scene_push" | "mp.scene_switch" | "mp.scene_load"
        ) {
            raw_edges.push(code_edge(
                "instantiates",
                owner,
                None,
                arg,
                "ast",
                "inferred",
                rel,
                l,
                c,
            ));
        } else if matches!(callee.as_str(), "mp.find" | "mp.entity" | "mp.play_sfx")
            || callee.starts_with("mp.ui_")
        {
            raw_edges.push(code_edge(
                "references",
                owner,
                None,
                arg,
                "ast",
                "inferred",
                rel,
                l,
                c,
            ));
        }
    }
}

fn push_err(rel: &str, msg: &str, out: &mut FileExtract) {
    out.diagnostics.push(GraphDiagnostic {
        file: rel.to_owned(),
        code: "GRAPH_PARSE_FAILED".to_owned(),
        message: msg.to_owned(),
    });
}

fn current_fn(blocks: &[Block], fn_nodes: &[GraphNode], fallback: &str) -> String {
    blocks
        .iter()
        .rev()
        .find_map(|b| match b {
            Block::Fn(idx) => Some(fn_nodes[*idx].id.clone()),
            _ => None,
        })
        .unwrap_or_else(|| fallback.to_owned())
}
