//! `syn`-based Rust AST extractor for `mp graph`.

use std::collections::BTreeMap;

use serde_json::json;
use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprCall, ExprMethodCall, ExprStruct, ImplItemFn, Item, ItemConst, ItemEnum, ItemFn,
    ItemImpl, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemUnion, ItemUse, TypeParamBound,
    Visibility,
};

use crate::graph_command::data_extract::FileExtract;
use crate::graph_command::model::{GraphDiagnostic, GraphNode, NodeSpan, code_edge};
use crate::graph_command::rust_extract_helpers::{
    flatten_use, handle_call, handle_method_call, handle_struct_expr, node_span,
    parse_cfg_features, path_to_string, push_edge, type_name, vis_label,
};
use crate::graph_command::scan::{ScannedFile, normalize_lf};

/// Extract Rust AST nodes and raw edges from one LF-normalized `.rs` file.
pub(crate) fn extract_rust(file: &ScannedFile, out: &mut FileExtract) -> bool {
    let rel = file.rel_path.as_str();
    let Ok(raw) = std::fs::read(&file.abs_path) else {
        push_err(rel, "could not read Rust source", out);
        return false;
    };
    let lf = normalize_lf(&raw);
    let Ok(text) = std::str::from_utf8(&lf) else {
        push_err(rel, "non-UTF-8 Rust source", out);
        return false;
    };
    let syntax = match syn::parse_file(text) {
        Ok(f) => f,
        Err(err) => {
            let line = err.span().start().line;
            push_err(rel, &format!("line {line}: {err}"), out);
            return false;
        }
    };
    RustVisitor::new(rel, out).visit_file(&syntax);
    true
}

fn push_err(rel: &str, msg: &str, out: &mut FileExtract) {
    out.diagnostics.push(GraphDiagnostic {
        file: rel.to_owned(),
        code: "GRAPH_PARSE_FAILED".to_owned(),
        message: msg.to_owned(),
    });
}

struct RustVisitor<'a> {
    file: &'a str,
    file_id: String,
    out: &'a mut FileExtract,
    seen_ids: BTreeMap<String, usize>,
    scope_stack: Vec<String>,
    impl_type: Option<String>,
    local_classes: BTreeMap<String, String>,
}

impl<'a> RustVisitor<'a> {
    fn new(file: &'a str, out: &'a mut FileExtract) -> Self {
        let file_id = format!("file:{file}");
        Self {
            file,
            scope_stack: vec![file_id.clone()],
            file_id,
            out,
            seen_ids: BTreeMap::new(),
            impl_type: None,
            local_classes: BTreeMap::new(),
        }
    }

    fn owner(&self) -> String {
        self.scope_stack
            .last()
            .cloned()
            .unwrap_or_else(|| self.file_id.clone())
    }

    fn unique_id(&mut self, base: String) -> String {
        let count = self.seen_ids.entry(base.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            base
        } else {
            format!("{base}#{count}")
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_sym(
        &mut self,
        kind: &str,
        item_kind: &str,
        name: String,
        vis: &Visibility,
        attrs: &[Attribute],
        span: NodeSpan,
        owner: Option<String>,
    ) -> String {
        let prefix = match kind {
            "class" => "class",
            "function" => "fn",
            "const" => "const",
            _ => kind,
        };
        let id = self.unique_id(format!("{prefix}:{}#{name}", self.file));
        let mut meta = BTreeMap::from([
            ("lang".to_owned(), json!("rust")),
            ("vis".to_owned(), json!(vis_label(vis))),
            ("item_kind".to_owned(), json!(item_kind)),
        ]);
        let feats = parse_cfg_features(attrs);
        if !feats.is_empty() {
            meta.insert("cfg_features".to_owned(), json!(feats));
        }
        self.out.nodes.push(GraphNode {
            id: id.clone(),
            kind: kind.to_owned(),
            name: name.clone(),
            file: Some(self.file.to_owned()),
            span: Some(span),
            meta,
        });
        let parent = owner.unwrap_or_else(|| self.file_id.clone());
        let (l, c) = (span.start_line, span.start_col);
        let e = code_edge(
            "contains",
            parent,
            Some(id.clone()),
            id.clone(),
            "ast",
            "verified",
            self.file,
            l,
            c,
        );
        self.out.edges.push(e);
        for attr in attrs {
            push_edge(
                self.out,
                self.file,
                "decorates",
                id.clone(),
                None,
                path_to_string(attr.path()),
                attr.pound_token.span,
            );
        }
        if kind == "class" {
            self.local_classes.entry(name).or_insert_with(|| id.clone());
        }
        id
    }
}

impl<'ast> Visit<'ast> for RustVisitor<'_> {
    fn visit_item_struct(&mut self, n: &'ast ItemStruct) {
        let sp = node_span(n.struct_token.span, n.ident.span());
        let name = n.ident.to_string();
        self.push_sym("class", "struct", name, &n.vis, &n.attrs, sp, None);
        visit::visit_item_struct(self, n);
    }
    fn visit_item_enum(&mut self, n: &'ast ItemEnum) {
        let sp = node_span(n.enum_token.span, n.brace_token.span.close());
        let name = n.ident.to_string();
        self.push_sym("class", "enum", name, &n.vis, &n.attrs, sp, None);
        visit::visit_item_enum(self, n);
    }
    fn visit_item_union(&mut self, n: &'ast ItemUnion) {
        let sp = node_span(n.union_token.span, n.fields.brace_token.span.close());
        let name = n.ident.to_string();
        self.push_sym("class", "union", name, &n.vis, &n.attrs, sp, None);
        visit::visit_item_union(self, n);
    }
    fn visit_item_trait(&mut self, n: &'ast ItemTrait) {
        let sp = node_span(n.trait_token.span, n.brace_token.span.close());
        let name = n.ident.to_string();
        let id = self.push_sym("class", "trait", name, &n.vis, &n.attrs, sp, None);
        for bound in &n.supertraits {
            if let TypeParamBound::Trait(tb) = bound {
                let s = tb
                    .path
                    .segments
                    .first()
                    .map_or(n.ident.span(), |x| x.ident.span());
                let t = path_to_string(&tb.path);
                push_edge(self.out, self.file, "extends", id.clone(), None, t, s);
            }
        }
        visit::visit_item_trait(self, n);
    }
    fn visit_item_const(&mut self, n: &'ast ItemConst) {
        if matches!(n.vis, Visibility::Public(_)) {
            let sp = node_span(n.const_token.span, n.semi_token.span);
            let name = n.ident.to_string();
            self.push_sym("const", "const", name, &n.vis, &n.attrs, sp, None);
        }
        visit::visit_item_const(self, n);
    }
    fn visit_item_static(&mut self, n: &'ast ItemStatic) {
        if matches!(n.vis, Visibility::Public(_)) {
            let sp = node_span(n.static_token.span, n.semi_token.span);
            let name = n.ident.to_string();
            self.push_sym("const", "static", name, &n.vis, &n.attrs, sp, None);
        }
        visit::visit_item_static(self, n);
    }
    fn visit_item_use(&mut self, n: &'ast ItemUse) {
        let mut paths = Vec::new();
        flatten_use(&n.tree, String::new(), &mut paths);
        for p in paths {
            let (out, f, fid) = (&mut *self.out, self.file, self.file_id.clone());
            push_edge(out, f, "imports", fid, None, p, n.use_token.span);
        }
    }
    fn visit_item_mod(&mut self, n: &'ast ItemMod) {
        if n.content.is_none() {
            let t = format!("mod::{}", n.ident);
            let (out, f, fid) = (&mut *self.out, self.file, self.file_id.clone());
            push_edge(out, f, "imports", fid, None, t, n.ident.span());
        }
        visit::visit_item_mod(self, n);
    }
    fn visit_item_fn(&mut self, n: &'ast ItemFn) {
        let sp = node_span(n.sig.fn_token.span, n.block.brace_token.span.close());
        let name = n.sig.ident.to_string();
        let id = self.push_sym("function", "fn", name, &n.vis, &n.attrs, sp, None);
        self.scope_stack.push(id);
        visit::visit_block(self, &n.block);
        self.scope_stack.pop();
    }
    fn visit_item_impl(&mut self, n: &'ast ItemImpl) {
        let self_ty = type_name(&n.self_ty);
        let owner_id = self_ty
            .as_deref()
            .and_then(|t| self.local_classes.get(t))
            .cloned();
        if let Some((_, tr, _)) = &n.trait_ {
            let from = owner_id.unwrap_or_else(|| self.file_id.clone());
            let t = path_to_string(tr);
            push_edge(
                self.out,
                self.file,
                "extends",
                from,
                None,
                t,
                n.impl_token.span,
            );
        }
        let prev = self
            .impl_type
            .replace(self_ty.unwrap_or_else(|| "impl".to_owned()));
        visit::visit_item_impl(self, n);
        self.impl_type = prev;
    }
    fn visit_impl_item_fn(&mut self, n: &'ast ImplItemFn) {
        let ty = self.impl_type.as_deref().unwrap_or("impl");
        let qname = format!("{ty}::{}", n.sig.ident);
        let owner = self.local_classes.get(ty).cloned();
        let sp = node_span(n.sig.fn_token.span, n.block.brace_token.span.close());
        let id = self.push_sym("function", "method", qname, &n.vis, &n.attrs, sp, owner);
        self.scope_stack.push(id);
        visit::visit_block(self, &n.block);
        self.scope_stack.pop();
    }
    fn visit_expr_call(&mut self, n: &'ast ExprCall) {
        handle_call(self.out, self.file, &self.owner(), n);
        visit::visit_expr_call(self, n);
    }
    fn visit_expr_method_call(&mut self, n: &'ast ExprMethodCall) {
        handle_method_call(self.out, self.file, &self.owner(), n);
        visit::visit_expr_method_call(self, n);
    }
    fn visit_expr_struct(&mut self, n: &'ast ExprStruct) {
        handle_struct_expr(self.out, self.file, &self.owner(), n);
        visit::visit_expr_struct(self, n);
    }
    fn visit_item(&mut self, i: &'ast Item) {
        visit::visit_item(self, i);
    }
}
