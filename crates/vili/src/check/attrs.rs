//! Declaration attributes (M4), following the official compiler (dev-2026-12,
//! `checker.cpp` `proc_decl_attribute`, `var_decl_attribute`, `foreign_block_decl_attribute`).
//!
//! Attributes that only affect diagnostics of invalid programs (`require_results`,
//! `deprecated`, `warning`) or code quality (`cold`, `optimization_mode`, ...) are accepted
//! and have no effect: Vili compiles valid programs the same either way. This is a
//! documented deviation (it accepts some programs the official compiler warns about or
//! rejects).

use super::*;

#[derive(Clone, Debug, Default)]
pub(super) struct Attrs {
    pub link_name: Option<String>,
    pub link_prefix: Option<String>,
    pub link_suffix: Option<String>,
    pub export: bool,
    pub linkage: Option<String>,
    pub require: bool,
    pub private: bool,
    pub builtin: bool,
    pub init: bool,
    pub fini: bool,
    pub thread_local: bool,
    /// Where `thread_local` was written (its diagnostics point there, as upstream's do).
    pub thread_local_at: Option<Span>,
    /// `@(static)` on a local variable: global storage (M4).
    pub static_: bool,
    pub disabled: bool,
    pub default_cc: Option<String>,
    pub enable_target_feature: Option<String>,
    pub rodata: bool,
    /// `@(deferred_in=P)`, `deferred_out`, `deferred_in_out`, `deferred_none` (M5): the
    /// procedure expression, resolved once the procedure is declared.
    pub deferred: Option<(DeferKind, ExprId)>,
}

/// Attributes accepted without effect (see the module documentation).
const IGNORED: &[&str] = &[
    "require_results",
    "cold",
    "optimization_mode",
    "no_instrumentation",
    "instrumentation_enter",
    "instrumentation_exit",
    "target_feature",
    "deprecated",
    "warning",
    "no_red_zone",
    "entry_point_only",
    "no_sanitize_address",
    "no_sanitize_memory",
    "no_sanitize_thread",
    "fast_math",
    "priority_index",
    // Read by the `foreign import` collection (M5.5 hardening).
    "extra_linker_flags",
    "ignore_duplicates",
    // Inputs of upstream's atomics analysis (`check_atomics.cpp`: "None of these
    // attributes affect code generation"); Vili does not run that analysis (M5).
    "futex",
    "futex_parameter",
    "synchronizes",
    "synchronizes_shared",
];

impl<'a> Checker<'a> {
    fn attr_string(&mut self, a: &Attribute) -> PResult<String> {
        let Some(v) = a.value else {
            return err(at(a.name.span), Category::Syntax, format!("'{}' expects a string value", self.nm(&a.name)));
        };
        let o = self.expr(self.ex(v), None)?;
        match o.val {
            Some(ConstVal::Str(s)) => Ok(String::from_utf8_lossy(&s).into_owned()),
            _ => err(at(self.ex(v).span), Category::TypeMismatch, format!("'{}' expects a constant string", self.nm(&a.name))),
        }
    }

    fn attr_bool(&mut self, a: &Attribute) -> PResult<bool> {
        let Some(v) = a.value else { return Ok(true) };
        let o = self.expr(self.ex(v), None)?;
        match o.val {
            Some(ConstVal::Bool(b)) => Ok(b),
            _ => err(at(self.ex(v).span), Category::TypeMismatch, format!("'{}' expects a constant boolean", self.nm(&a.name))),
        }
    }

    /// Are all of `list` attributes without an effect in Vili (hints such as `cold`)?
    pub(super) fn attrs_ignorable(&self, list: &[Attribute]) -> bool {
        // `enable_target_feature` has no effect on code generation in Vili; on a local
        // procedure it is recorded (`pending_features`) for the inlining check (M7.5).
        list.iter().all(|a| IGNORED.contains(&self.nm(&a.name)) || self.nm(&a.name) == "enable_target_feature")
    }

    /// Read a declaration's attributes. Unknown attributes are refused as unsupported.
    pub(super) fn attrs(&mut self, list: &[Attribute]) -> PResult<Attrs> {
        let mut r = Attrs::default();
        for a in list {
            let name = self.nm(&a.name).to_string();
            match name.as_str() {
                "link_name" => r.link_name = Some(self.attr_string(a)?),
                // M7.5: checked at `#force_inline` calls (upstream `check_call_expr`).
                "enable_target_feature" => r.enable_target_feature = Some(self.attr_string(a)?),
                "link_prefix" => r.link_prefix = Some(self.attr_string(a)?),
                "link_suffix" => r.link_suffix = Some(self.attr_string(a)?),
                "linkage" => r.linkage = Some(self.attr_string(a)?),
                "default_calling_convention" => r.default_cc = Some(self.attr_string(a)?),
                "export" => r.export = self.attr_bool(a)?,
                "require" => r.require = self.attr_bool(a)?,
                "private" => r.private = true,
                "builtin" => r.builtin = true,
                // `@(test)` (M5.5): marks a procedure for `vili test`, which finds it in the
                // syntax tree; in other builds it is an ordinary procedure.
                "test" => {}
                "init" => r.init = true,
                "fini" => r.fini = true,
                "thread_local" => {
                    // Upstream accepts no value or one of the LLVM model names; Mach-O has one
                    // model, so the name has no effect.
                    if a.value.is_some() {
                        let model = self.attr_string(a)?;
                        if !["default", "globaldynamic", "localdynamic", "initialexec", "localexec"].contains(&model.as_str()) {
                            return err(at(a.name.span), Category::InvalidOp, format!("Invalid thread local model '{model}'"));
                        }
                    }
                    r.thread_local = true;
                    r.thread_local_at = Some(a.name.span);
                }
                "static" => r.static_ = true,
                "rodata" => r.rodata = true,
                "deferred_in" | "deferred_out" | "deferred_in_out" | "deferred_none" => {
                    let Some(v) = a.value else {
                        return err(at(a.name.span), Category::Syntax, format!("'{name}' expects a procedure"));
                    };
                    let kind = match name.as_str() {
                        "deferred_in" => DeferKind::In,
                        "deferred_out" => DeferKind::Out,
                        "deferred_in_out" => DeferKind::InOut,
                        _ => DeferKind::None,
                    };
                    if r.deferred.is_some() {
                        return err(at(a.name.span), Category::InvalidOp, "A procedure can only have one 'deferred_*' attribute");
                    }
                    r.deferred = Some((kind, v));
                }
                "disabled" => r.disabled = self.attr_bool(a)?,
                n if IGNORED.contains(&n) => {}
                _ => return err(at(a.name.span), Category::Unsupported, format!("attribute '{name}' is not supported by Vili yet")),
            }
        }
        Ok(r)
    }

    /// Whether a declaration is private to its file: `@(private="file")`, or any declaration
    /// of a file tagged `#+private file` (M7: two such files may each declare the same name,
    /// as upstream; Vili refused the second as a redeclaration). Read in pass 1.
    /// In such a file, `@(private="package")` or a bare `@(private)` (which means the
    /// package) makes a declaration package-wide again (core:nbio's `_Event_Loop`, ols's
    /// `add_populate_switch_cases_action`; the bare form: M7.5 final audit).
    pub(super) fn is_file_private(&self, list: &[Attribute]) -> bool {
        let private_is = |want: &[u8]| {
            list.iter()
                .any(|a| self.nm(&a.name) == "private" && a.value.is_some_and(|v| matches!(self.ex(v).kind, ExprKind::Str(s) if self.file.lit(s) == want)))
        };
        if private_is(b"file") {
            return true;
        }
        let tagged = self.file.file_tags.get(self.cur_file).is_some_and(|tags| tags.iter().any(|tg| tg.name == "private" && tg.value == "file"));
        let bare_private = list.iter().any(|a| self.nm(&a.name) == "private" && a.value.is_none());
        tagged && !private_is(b"package") && !bare_private
    }

    /// Whether a package-level declaration with these attributes is hidden from other
    /// packages (upstream `EntityFlag_NotExported` and `AstFile_IsPrivatePkg`/`IsPrivateFile`):
    /// `@(private)` with any value, or any declaration of a file tagged `#+private` (M7.5).
    pub(super) fn is_not_exported(&self, list: &[Attribute]) -> bool {
        list.iter().any(|a| self.nm(&a.name) == "private")
            || self.file.file_tags.get(self.cur_file).is_some_and(|tags| tags.iter().any(|tg| tg.name == "private"))
    }

    /// The `builtin` attribute alone, read without evaluating the others (pass 1).
    pub(super) fn has_builtin_attr(&self, list: &[Attribute]) -> bool {
        list.iter().any(|a| self.nm(&a.name) == "builtin")
    }
}

impl<'a> Checker<'a> {
    /// Resolve procedure `pid`'s `deferred_*` attribute (upstream `check_proc_decl`'s
    /// checks of `deferred_procedure`): the deferred procedure takes the call's arguments
    /// (`in`), results (`out`), both (`in_out`) or nothing (`none`), with identical types.
    pub(super) fn resolve_deferred(&mut self, pid: usize, kind: DeferKind, x: ExprId) -> PResult<()> {
        let xe = self.ex(x);
        self.expr(xe, None)?;
        let target = self.out.ident(strip_parens(self.file, xe).id).and_then(|s| match &self.out.syms[s].kind {
            SymKind::Proc(p) => Some(*p),
            _ => None,
        });
        let Some(d) = target else {
            return err(at(xe.span), Category::InvalidOp, format!("'{}' is not a procedure", self.text(xe)));
        };
        if self.out.procs[d].poly {
            return err(at(xe.span), Category::Unsupported, "a polymorphic 'deferred_*' procedure is not supported by Vili yet");
        }
        let p = &self.out.procs[pid];
        let want: Vec<TypeId> = match kind {
            DeferKind::In => p.params.clone(),
            DeferKind::Out => p.results.clone(),
            DeferKind::InOut => p.params.iter().chain(&p.results).copied().collect(),
            DeferKind::None => Vec::new(),
        };
        let got = self.out.procs[d].params.clone();
        let same = want.len() == got.len() && want.iter().zip(&got).all(|(&a, &b)| self.out.tt.identical(a, b));
        if !same || self.out.procs[d].variadic.is_some() || self.out.procs[d].c_vararg {
            let what = match kind {
                DeferKind::In => "the parameters of",
                DeferKind::Out => "the results of",
                DeferKind::InOut => "the parameters and results of",
                DeferKind::None => "no parameters, as",
            };
            return err(at(xe.span), Category::TypeMismatch, format!("Deferred procedure '{}' must take {what} '{}'", self.text(xe), self.out.procs[pid].name));
        }
        self.out.procs[pid].deferred = Some((kind, d));
        Ok(())
    }
}
