//! Symbols, scopes, declaration and name lookup, the predeclared (universe) scope.

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn add_sym(&mut self, name: Option<Sym>, span: Span, kind: SymKind) -> SymId {
        self.out.syms.push(Symbol { name, span, kind });
        self.out.syms.len() - 1
    }

    pub(super) fn declare(&mut self, name: &Name, kind: SymKind) -> PResult<SymId> {
        if self.nm(name) == "_" {
            // The blank identifier declares nothing.
            return Ok(self.add_sym(Some(name.sym), name.span, kind));
        }
        if self.scopes.last().unwrap().contains_key(&name.sym) {
            return err(at(name.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", self.nm(name)));
        }
        let id = self.add_sym(Some(name.sym), name.span, kind);
        self.scopes.last_mut().unwrap().insert(name.sym, id);
        Ok(id)
    }

    pub(super) fn lookup(&self, name: Sym) -> Option<SymId> {
        self.scopes.iter().rev().find_map(|s| s.get(&name).copied())
    }

    /// Predeclared names. Every one gets a symbol (so symbol ids do not depend on the
    /// source), but only names that occur in the source can be looked up and are bound.
    pub(super) fn universe(&mut self) {
        let mut scope = Scope::default();
        let types: &[(&str, TypeId)] = &[
            ("i8", TypeId::int(IntTy::I8)),
            ("i16", TypeId::int(IntTy::I16)),
            ("i32", TypeId::int(IntTy::I32)),
            ("i64", TypeId::int(IntTy::I64)),
            ("u8", TypeId::int(IntTy::U8)),
            ("byte", TypeId::int(IntTy::U8)),
            ("u16", TypeId::int(IntTy::U16)),
            ("u32", TypeId::int(IntTy::U32)),
            ("u64", TypeId::int(IntTy::U64)),
            ("int", TypeId::int(IntTy::Int)),
            ("uint", TypeId::int(IntTy::Uint)),
            ("uintptr", TypeId::int(IntTy::Uintptr)),
            ("rune", TypeId::int(IntTy::Rune)),
            ("bool", TypeId::BOOL),
            ("f32", TypeId::F32),
            ("f64", TypeId::F64),
            ("cstring", TypeId::CSTRING),
            ("string", TypeId::STRING),
            ("rawptr", TypeId::RAWPTR),
        ];
        let names = &self.file.names;
        let mut bind = |c: &mut Self, n: &str, kind: SymKind| {
            let sym = names.lookup(n);
            let id = c.add_sym(sym, Span::default(), kind);
            if let Some(sym) = sym {
                scope.insert(sym, id);
            }
        };
        for (n, t) in types {
            bind(self, n, SymKind::TypeName(*t));
        }
        for (n, v) in [("true", true), ("false", false)] {
            bind(self, n, SymKind::Const { ty: TypeId::UNTYPED_BOOL, val: ConstVal::Bool(v) });
        }
        bind(self, "nil", SymKind::Nil);
        for (n, b) in [
            ("len", Builtin::Len),
            ("cap", Builtin::Cap),
            ("size_of", Builtin::SizeOf),
            ("align_of", Builtin::AlignOf),
            ("offset_of", Builtin::OffsetOf),
            ("card", Builtin::Card),
        ] {
            bind(self, n, SymKind::Builtin(b));
        }
        for n in UNSUPPORTED_BUILTINS {
            bind(self, n, SymKind::Unsupported);
        }
        self.scopes.push(scope);
    }
}
