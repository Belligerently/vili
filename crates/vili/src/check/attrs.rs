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
    pub rodata: bool,
}

/// Attributes accepted without effect (see the module documentation).
const IGNORED: &[&str] = &[
    "require_results",
    "cold",
    "optimization_mode",
    "no_instrumentation",
    "instrumentation_enter",
    "instrumentation_exit",
    "enable_target_feature",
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
    "extra_linker_flags",
    "ignore_duplicates",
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
        list.iter().all(|a| IGNORED.contains(&self.nm(&a.name)))
    }

    /// Read a declaration's attributes. Unknown attributes are refused as unsupported.
    pub(super) fn attrs(&mut self, list: &[Attribute]) -> PResult<Attrs> {
        let mut r = Attrs::default();
        for a in list {
            let name = self.nm(&a.name).to_string();
            match name.as_str() {
                "link_name" => r.link_name = Some(self.attr_string(a)?),
                "link_prefix" => r.link_prefix = Some(self.attr_string(a)?),
                "link_suffix" => r.link_suffix = Some(self.attr_string(a)?),
                "linkage" => r.linkage = Some(self.attr_string(a)?),
                "default_calling_convention" => r.default_cc = Some(self.attr_string(a)?),
                "export" => r.export = self.attr_bool(a)?,
                "require" => r.require = self.attr_bool(a)?,
                "private" => r.private = true,
                "builtin" => r.builtin = true,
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
                "disabled" => r.disabled = self.attr_bool(a)?,
                n if IGNORED.contains(&n) => {}
                _ => return err(at(a.name.span), Category::Unsupported, format!("attribute '{name}' is not supported by Vili yet")),
            }
        }
        Ok(r)
    }

    /// Whether the attributes include `@(private="file")` (read in pass 1).
    pub(super) fn is_file_private(&self, list: &[Attribute]) -> bool {
        list.iter()
            .any(|a| self.nm(&a.name) == "private" && a.value.is_some_and(|v| matches!(self.ex(v).kind, ExprKind::Str(s) if self.file.lit(s) == b"file")))
    }

    /// The `builtin` attribute alone, read without evaluating the others (pass 1).
    pub(super) fn has_builtin_attr(&self, list: &[Attribute]) -> bool {
        list.iter().any(|a| self.nm(&a.name) == "builtin")
    }
}
