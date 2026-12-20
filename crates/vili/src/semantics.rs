//! Name-resolution export for the comparison with the official compiler's
//! `-export-semantics` (M4, `difftest semantics`).
//!
//! For every identifier of the program's source files that the checker resolved (plain
//! identifiers, the member of a package selector) and every declared name, one record:
//! the file and byte offset of the occurrence, the name, the entity kind in upstream's
//! vocabulary (`semantics_writer.cpp` `semantics_entity_kind`), the file and offset of the
//! declaration (none for predeclared names) and the entity's type as Vili spells it
//! (upstream gives a type entity its base type).
//!
//! Not exported (documented oracle limits): struct fields (Vili keeps no field declaration
//! positions), identifiers inside generic procedure bodies (resolved per instance), labels,
//! foreign library names and the parameters of foreign procedures, implicit selectors
//! (`.Red`), parameter names of named arguments, `case nil`, and the type of a generic
//! procedure.

use crate::ast::{ExprId, ExprKind, File};
use crate::check::{CallTarget, Checked, SymKind};
use crate::intern::{FxHashMap, FxHashSet};
use crate::source::SourceFile;
use std::fmt::Write;

fn kind_name(k: &SymKind) -> Option<&'static str> {
    Some(match k {
        SymKind::Const { .. } | SymKind::ConstExpr { .. } => "Constant",
        SymKind::TypeName(_) | SymKind::RecordTemplate(_) => "Type",
        SymKind::Var { is_param: true, .. } => "Parameter",
        SymKind::Var { .. } => "Variable",
        SymKind::Proc(_) => "Procedure",
        SymKind::ProcGroup(_) => "Group",
        SymKind::ForeignLib(_) => "Library",
        SymKind::Builtin(_) => "Builtin",
        SymKind::Nil => "Nil",
        SymKind::Package(_) | SymKind::Intrinsics | SymKind::BuiltinPkg => "Import",
        SymKind::Unsupported | SymKind::Pending(_) | SymKind::InProgress | SymKind::LocalPending { .. } => return None,
    })
}

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The records as JSON: `{"uses": [rec, ...], "definitions": [rec, ...]}` with
/// `rec = [path, offset, name, kind, decl_path|null, decl_offset, type|null]`.
pub fn export(file: &File, ck: &Checked, src: &SourceFile) -> String {
    ck.inst.set(0);
    // The declaring symbol of each procedure, and the named results (upstream: parameters
    // of the procedure; Vili: assignable variables of the parameter scope).
    let mut proc_sym = FxHashMap::default();
    let mut decl_sym = FxHashMap::default();
    for (i, s) in ck.syms.iter().enumerate() {
        if let SymKind::Proc(p) = s.kind {
            proc_sym.entry(p).or_insert(i);
            if let Some(d) = ck.procs[p].decl {
                decl_sym.entry(d).or_insert(i);
            }
        }
    }
    // An instance of a generic procedure is reported as the generic one (upstream
    // `semantics_declared_entity`).
    let declaring = |p: usize| proc_sym.get(&p).or_else(|| ck.procs[p].decl.and_then(|d| decl_sym.get(&d))).copied();
    let results: FxHashSet<usize> = ck.procs.iter().flat_map(|p| p.result_syms.iter().copied()).collect();
    // A call through a procedure group: upstream records the callee name as the selected
    // procedure.
    let mut chosen = FxHashMap::default();
    for i in 0..file.expr_count() {
        let id = ExprId(i as u32);
        if let ExprKind::Call { callee: f, .. } = file.expr(id).kind {
            let mut callee = f;
            while let ExprKind::Paren(x) = file.expr(callee).kind {
                callee = x;
            }
            let group = ck.ident(callee).is_some_and(|g| matches!(ck.syms[g].kind, SymKind::ProcGroup(_)));
            if let (true, Some(CallTarget::Proc(p))) = (group, ck.call(id))
                && let Some(s) = declaring(p)
            {
                chosen.insert(callee, s);
            }
        }
    }
    let mut uses = Vec::new();
    for i in 0..file.expr_count() {
        let id = ExprId(i as u32);
        let e = file.expr(id);
        let at = match e.kind {
            ExprKind::Ident(_) => e.span.lo,
            ExprKind::Selector { name, .. } if !ck.selections.contains_key(&ck.key(id.0)) => name.span.lo,
            _ => continue,
        };
        if let Some(s) = chosen.get(&id).copied().or_else(|| ck.ident(id)) {
            uses.push((at, s));
        }
    }
    uses.sort_unstable();
    uses.dedup();
    let mut defs: Vec<(u32, usize)> =
        // Import names are not exported as definitions (upstream gives them no position).
        ck.syms
            .iter()
            .enumerate()
            .filter(|(_, s)| s.name.is_some() && s.span.hi > s.span.lo && kind_name(&s.kind).is_some_and(|k| k != "Import"))
            .map(|(i, s)| (s.span.lo, i))
            .collect();
    defs.sort_unstable();
    defs.dedup_by_key(|d| d.0);

    let rec = |out: &mut String, at: u32, s: usize| {
        let sym = &ck.syms[s];
        let Some(kind) = kind_name(&sym.kind) else { return };
        let kind = if results.contains(&s) { "Parameter" } else { kind };
        let (_, path, off) = src.file_offset(at);
        out.push('[');
        json_str(path, out);
        let _ = write!(out, ",{off},");
        json_str(sym.name.map_or("", |n| file.str(n)), out);
        out.push(',');
        json_str(kind, out);
        out.push(',');
        if sym.span.hi > sym.span.lo {
            let (_, dpath, doff) = src.file_offset(sym.span.lo);
            json_str(dpath, out);
            let _ = write!(out, ",{doff},");
        } else {
            out.push_str("null,-1,");
        }
        let ty = match &sym.kind {
            SymKind::Const { ty, .. } | SymKind::ConstExpr { ty, .. } | SymKind::Var { ty, .. } => Some(*ty),
            SymKind::TypeName(t) => Some(ck.tt.base(*t).unwrap_or(*t)),
            SymKind::Proc(p) => Some(ck.procs[*p].ty),
            _ => None,
        };
        // A generic procedure has no type in Vili (only its instances do).
        match ty.filter(|&t| t != crate::types::TypeId::INVALID) {
            Some(t) => json_str(&ck.tt.name(t), out),
            None => out.push_str("null"),
        }
        out.push_str("],\n");
    };
    let mut out = String::from("{\"uses\": [\n");
    for &(at, s) in &uses {
        rec(&mut out, at, s);
    }
    trim_comma(&mut out);
    out.push_str("],\n\"definitions\": [\n");
    for &(at, s) in &defs {
        rec(&mut out, at, s);
    }
    trim_comma(&mut out);
    out.push_str("]}\n");
    out
}

fn trim_comma(out: &mut String) {
    if out.ends_with(",\n") {
        out.truncate(out.len() - 2);
        out.push('\n');
    }
}
