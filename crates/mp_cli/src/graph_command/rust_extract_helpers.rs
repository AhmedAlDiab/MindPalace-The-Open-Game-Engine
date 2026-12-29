//! Helpers for `syn`-based Rust AST extraction in `mp graph`.

use proc_macro2::Span;
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Expr, ExprCall, ExprLit, ExprMethodCall, ExprPath, ExprStruct, Lit, Meta, Path,
    Token, Type, UseTree, Visibility,
};

use crate::graph_command::data_extract::FileExtract;
use crate::graph_command::model::{NodeSpan, code_edge};

pub(super) fn push_edge(
    out: &mut FileExtract,
    file: &str,
    kind: &str,
    from: String,
    to: Option<String>,
    target: String,
    sp: Span,
) {
    let s = sp.start();
    let conf = if to.is_some() { "verified" } else { "inferred" };
    out.edges.push(code_edge(
        kind,
        from,
        to,
        target,
        "ast",
        conf,
        file,
        s.line as u32,
        s.column as u32 + 1,
    ));
}

pub(super) fn handle_call(out: &mut FileExtract, file: &str, owner: &str, n: &ExprCall) {
    if let Expr::Path(ExprPath { path, .. }) = n.func.as_ref() {
        let short = path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        let sp = path
            .segments
            .last()
            .map_or(n.paren_token.span.open(), |s| s.ident.span());
        push_edge(
            out,
            file,
            "calls",
            owner.to_owned(),
            None,
            path_to_string(path),
            sp,
        );
        call_extras(out, file, owner, &short, &n.args, sp);
    }
}

pub(super) fn handle_method_call(
    out: &mut FileExtract,
    file: &str,
    owner: &str,
    n: &ExprMethodCall,
) {
    let m = n.method.to_string();
    push_edge(
        out,
        file,
        "calls",
        owner.to_owned(),
        None,
        m.clone(),
        n.method.span(),
    );
    call_extras(out, file, owner, &m, &n.args, n.method.span());
}

pub(super) fn handle_struct_expr(out: &mut FileExtract, file: &str, owner: &str, n: &ExprStruct) {
    let target = path_to_string(&n.path);
    let sp = n
        .path
        .segments
        .last()
        .map_or(n.brace_token.span.open(), |s| s.ident.span());
    push_edge(
        out,
        file,
        "instantiates",
        owner.to_owned(),
        None,
        target.clone(),
        sp,
    );
    if target == "SpriteRenderer" || target.ends_with("::SpriteRenderer") {
        for f in &n.fields {
            if matches!(&f.member, syn::Member::Named(id) if id == "frame" || id == "atlas")
                && let Some(lit) = str_lit(&f.expr)
            {
                push_edge(out, file, "references", owner.to_owned(), None, lit, sp);
            }
        }
    }
}

fn call_extras(
    out: &mut FileExtract,
    file: &str,
    owner: &str,
    callee: &str,
    args: &Punctuated<Expr, Token![,]>,
    sp: Span,
) {
    if matches!(callee, "add_fixed_system" | "add_unscaled_system")
        && let Some(Expr::Path(ep)) = args.first()
    {
        push_edge(
            out,
            file,
            "registers_system",
            owner.to_owned(),
            None,
            path_to_string(&ep.path),
            sp,
        );
    }
    if is_ref_fn(callee) {
        for arg in args {
            if let Some(lit) = str_lit(arg) {
                push_edge(out, file, "references", owner.to_owned(), None, lit, sp);
            }
        }
    }
}

pub(super) fn node_span(start: Span, end: Span) -> NodeSpan {
    let s = start.start();
    let e = end.end();
    NodeSpan {
        start_line: s.line as u32,
        end_line: e.line as u32,
        start_col: s.column as u32 + 1,
        end_col: e.column as u32 + 1,
    }
}

pub(super) fn vis_label(vis: &Visibility) -> &'static str {
    match vis {
        Visibility::Public(_) => "pub",
        Visibility::Restricted(_) => "pub(restricted)",
        Visibility::Inherited => "private",
    }
}

pub(super) fn path_to_string(path: &Path) -> String {
    path.segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

pub(super) fn type_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(tp) => tp.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

fn str_lit(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => Some(s.value()),
        _ => None,
    }
}

pub(super) fn flatten_use(tree: &UseTree, prefix: String, out: &mut Vec<String>) {
    match tree {
        UseTree::Path(p) => flatten_use(&p.tree, join_mod(&prefix, &p.ident.to_string()), out),
        UseTree::Name(n) => out.push(join_mod(&prefix, &n.ident.to_string())),
        UseTree::Rename(r) => out.push(join_mod(&prefix, &r.ident.to_string())),
        UseTree::Glob(_) => out.push(join_mod(&prefix, "*")),
        UseTree::Group(g) => g
            .items
            .iter()
            .for_each(|i| flatten_use(i, prefix.clone(), out)),
    }
}

fn join_mod(prefix: &str, seg: &str) -> String {
    if prefix.is_empty() {
        seg.to_owned()
    } else {
        format!("{prefix}::{seg}")
    }
}

pub(super) fn parse_cfg_features(attrs: &[Attribute]) -> Vec<String> {
    let mut feats = Vec::new();
    for attr in attrs {
        if attr.path().is_ident("cfg") {
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("feature")
                    && let Ok(v) = meta.value()
                    && let Ok(Lit::Str(s)) = v.parse::<Lit>()
                {
                    feats.push(s.value());
                } else if let Meta::List(_) = attr.meta {
                    let _ = meta
                        .value()
                        .and_then(|v| v.parse::<proc_macro2::TokenStream>());
                }
                Ok(())
            });
        }
    }
    feats.sort_unstable();
    feats.dedup();
    feats
}

fn is_ref_fn(callee: &str) -> bool {
    matches!(
        callee,
        "find" | "find_named" | "entity" | "spawn_prefab" | "spawn" | "set_text"
    ) || callee.starts_with("ui_set_")
}
