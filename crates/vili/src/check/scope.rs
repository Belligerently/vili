//! Symbols, scopes, declaration and name lookup, the predeclared (universe) scope.

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn add_sym(&mut self, name: Option<Sym>, span: Span, kind: SymKind) -> SymId {
        self.out.syms.push(Symbol { name, span, kind });
        self.out.syms.len() - 1
    }

    pub(super) fn declare(&mut self, name: &Name, kind: SymKind) -> PResult<SymId> {
        let in_file = matches!(kind, SymKind::Package(_) | SymKind::Intrinsics | SymKind::BuiltinPkg | SymKind::ForeignLib(_));
        self.declare_at(name, kind, in_file)
    }

    /// Declare `name`; at package level, `file_scope` puts it in the current file's scope
    /// (imports, foreign libraries and `@(private="file")` declarations).
    pub(super) fn declare_at(&mut self, name: &Name, kind: SymKind, file_scope: bool) -> PResult<SymId> {
        if self.nm(name) == "_" {
            // The blank identifier declares nothing.
            return Ok(self.add_sym(Some(name.sym), name.span, kind));
        }
        let in_file = file_scope && self.scopes.len() == 1;
        let clash = if self.scopes.len() > 1 {
            self.scopes.last().unwrap().contains_key(&name.sym)
        } else {
            // Package and file scopes of one package share a namespace, except that an
            // import may share its name with a package-level declaration: the file sees the
            // import, the package's other files the declaration (upstream: they are in
            // different scopes; `core:compress/lzma` declares `compress` and imports
            // `core:compress`; M5.5).
            let file_clash = |c: &Self, s: SymId| !(matches!(c.out.syms[s].kind, SymKind::Package(_)) && !in_file);
            // A `@(private="file")` declaration is in its file's scope: it may share its
            // name with a package-level declaration of another file, which the package's
            // other files see (upstream; M5.5: markdown-preview and `tests/internal`).
            let pkg_clash =
                self.pkg_scopes[self.cur_pkg].get(&name.sym).is_some_and(|&s| !in_file || self.file.file_of(self.out.syms[s].span.lo) == self.cur_file);
            pkg_clash || self.file_scopes[self.cur_file].get(&name.sym).is_some_and(|&s| file_clash(self, s))
        };
        if clash {
            return err(at(name.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", self.nm(name)));
        }
        let id = self.add_sym(Some(name.sym), name.span, kind);
        let scope = if self.scopes.len() > 1 {
            self.scopes.last_mut().unwrap()
        } else if in_file {
            &mut self.file_scopes[self.cur_file]
        } else {
            &mut self.pkg_scopes[self.cur_pkg]
        };
        scope.insert(name.sym, id);
        Ok(id)
    }

    /// Local scopes (innermost first), then the current file's and package's scopes, then
    /// the universe.
    pub(super) fn lookup(&self, name: Sym) -> Option<SymId> {
        let r = self.scopes[1..]
            .iter()
            .rev()
            .chain([&self.file_scopes[self.cur_file], &self.pkg_scopes[self.cur_pkg], &self.scopes[0]])
            .find_map(|s| s.get(&name).copied());
        if self.when_owner.is_some()
            && let Some(s) = r
        {
            self.note_when_use(s);
        }
        r
    }

    /// A predeclared enum type (upstream `add_global_enum_type`).
    pub(super) fn global_enum(&mut self, name: &str, values: &[(&str, i128)], base: TypeId) -> TypeId {
        let fields: Vec<(Sym, i128)> = values.iter().map(|&(n, v)| (self.out.tt.names.intern(n), v)).collect();
        let named = self.out.tt.declare_named(name, Core::Enum, false);
        let e = self.out.tt.intern(crate::types::TypeKind::Enum(crate::types::EnumType { base, fields: fields.into(), declared: base }));
        self.out.tt.set_base(named, e);
        named
    }

    fn build_constants(&mut self) -> Vec<(&'static str, SymKind)> {
        let int = TypeId::int(IntTy::Int);
        let k = |ty: TypeId, v: i128| SymKind::Const { ty, val: ConstVal::Int(BigInt::from_i128(v)) };
        let b = |v: bool| SymKind::Const { ty: TypeId::UNTYPED_BOOL, val: ConstVal::Bool(v) };
        let st = |v: &str| SymKind::Const { ty: TypeId::UNTYPED_STRING, val: ConstVal::Str(Rc::from(v.as_bytes())) };
        let os = self.global_enum(
            "Odin_OS_Type",
            &[
                ("Unknown", 0),
                ("Windows", 1),
                ("Darwin", 2),
                ("Linux", 3),
                ("FreeBSD", 4),
                ("OpenBSD", 5),
                ("NetBSD", 6),
                ("WASI", 7),
                ("JS", 8),
                ("Orca", 9),
                ("Freestanding", 10),
            ],
            int,
        );
        let arch = self.global_enum(
            "Odin_Arch_Type",
            &[("Unknown", 0), ("amd64", 1), ("i386", 2), ("arm32", 3), ("arm64", 4), ("wasm32", 5), ("wasm64p32", 6), ("riscv64", 7)],
            int,
        );
        let mode =
            self.global_enum("Odin_Build_Mode_Type", &[("Executable", 0), ("Dynamic", 1), ("Static", 2), ("Object", 3), ("Assembly", 4), ("LLVM_IR", 5)], int);
        let endian = self.global_enum("Odin_Endian_Type", &[("Little", 0), ("Big", 1)], int);
        let sub =
            self.global_enum("Odin_Platform_Subtarget_Type", &[("Default", 0), ("iPhone", 1), ("iPhoneSimulator", 2), ("Android", 3), ("Playdate", 4)], int);
        let pos = self.global_enum("Odin_Error_Pos_Style_Type", &[("Default", 0), ("Unix", 1)], int);
        let opt = self.global_enum("Odin_Optimization_Mode", &[("None", -1), ("Minimal", 0), ("Size", 1), ("Speed", 2), ("Aggressive", 3)], int);
        let winsub = self.global_enum(
            "Odin_Windows_Subsystem_Type",
            &[
                ("Unknown", 0),
                ("Boot_Application", 1),
                ("Console", 2),
                ("EFI_Application", 3),
                ("EFI_Boot_Service_Driver", 4),
                ("EFI_Rom", 5),
                ("EFI_Runtime_Driver", 6),
                ("Native", 7),
                ("Posix", 8),
                ("Windows", 9),
                ("Windows_CE", 10),
            ],
            int,
        );
        // Upstream `ProcCallingConvention` (`_` is the inline-assembly convention).
        let cc = self.global_enum(
            "Odin_Calling_Convention",
            &[
                ("Invalid", 0),
                ("Odin", 1),
                ("Contextless", 2),
                ("CDecl", 3),
                ("Std_Call", 4),
                ("Fast_Call", 5),
                ("None", 6),
                ("Naked", 7),
                ("_", 8),
                ("Win64", 9),
                ("SysV", 10),
                ("PreserveNone", 11),
                ("PreserveMost", 12),
                ("PreserveAll", 13),
                ("Vector_Call", 14),
            ],
            TypeId::int(IntTy::U8),
        );
        let san = self.global_enum("Odin_Sanitizer_Flag", &[("Address", 0), ("Memory", 1), ("Thread", 2)], int);
        let san_bits = self.out.tt.intern(crate::types::TypeKind::BitSet { elem: san, lo: 0, hi: 2, underlying: Some(TypeId::int(IntTy::U32)) });
        let san_flags = self.out.tt.declare_named("Odin_Sanitizer_Flags", Core::BitSet, false);
        self.out.tt.set_base(san_flags, san_bits);
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i128);
        let project = {
            let first = self.file.packages.first().and_then(|p| p.files.first()).map(|&f| self.file_path(f as usize)).unwrap_or_default();
            let dir = std::path::Path::new(&first).parent().map(|d| std::fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf()));
            match dir.as_ref().and_then(|d| d.file_name()) {
                Some(n) => n.to_string_lossy().into_owned(),
                None => "/".to_string(),
            }
        };
        vec![
            ("ODIN_VENDOR", st("odin")),
            ("ODIN_ROOT", st(&self.prog.odin_root.clone())),
            ("ODIN_VERSION", st("dev-2026-12")),
            // Upstream: the name of the initial package's directory (M5; was "").
            ("ODIN_BUILD_PROJECT_NAME", st(&project)),
            ("ODIN_BEDROCK", b(false)),
            ("ODIN_WINDOWS_SUBSYSTEM", k(winsub, 0)),
            ("ODIN_WINDOWS_SUBSYSTEM_STRING", st("UNKNOWN")),
            ("ODIN_OS", k(os, 2)),
            ("ODIN_DEFAULT_CALLING_CONVENTION", k(cc, 1)),
            ("ODIN_OS_STRING", st("darwin")),
            ("ODIN_ARCH", k(arch, 4)),
            ("ODIN_ARCH_STRING", st("arm64")),
            ("ODIN_MICROARCH_STRING", st("apple-m1")),
            ("ODIN_BUILD_MODE", k(mode, 0)),
            ("ODIN_ENDIAN", k(endian, 0)),
            ("ODIN_ENDIAN_STRING", st("little")),
            ("ODIN_PLATFORM_SUBTARGET", k(sub, 0)),
            ("ODIN_ERROR_POS_STYLE", k(pos, 0)),
            ("ODIN_MINIMUM_OS_VERSION", k(TypeId::UNTYPED_INT, 110000)),
            ("ODIN_DEBUG", b(false)),
            ("ODIN_DISABLE_ASSERT", b(self.prog.disable_assert)),
            ("ODIN_DEFAULT_TO_NIL_ALLOCATOR", b(false)),
            ("ODIN_NO_BOUNDS_CHECK", b(self.prog.no_bounds_check)),
            ("ODIN_NO_TYPE_ASSERT", b(false)),
            ("ODIN_DEFAULT_TO_PANIC_ALLOCATOR", b(false)),
            ("ODIN_NO_CRT", b(false)),
            ("ODIN_USE_SEPARATE_MODULES", b(true)),
            // True under `vili test`, as under `odin test` (M5.5 hardening).
            ("ODIN_TEST", b(self.prog.entry.as_deref() == Some(crate::loader::TEST_ENTRY))),
            ("ODIN_NO_ENTRY_POINT", b(false)),
            ("ODIN_FOREIGN_ERROR_PROCEDURES", b(false)),
            ("ODIN_NO_RTTI", b(false)),
            ("ODIN_VALGRIND_SUPPORT", b(false)),
            ("ODIN_COMPILE_TIMESTAMP", k(TypeId::UNTYPED_INT, timestamp)),
            ("ODIN_VERSION_HASH", st("709b1cf")),
            // Vili's native backend has no f16 arithmetic: the runtime then uses its
            // documented `u16` representation (as upstream does for wasm and darwin/amd64).
            ("__ODIN_LLVM_F16_SUPPORTED", b(false)),
            ("ODIN_SANITIZER_FLAGS", k(san_flags, 0)),
            ("ODIN_OPTIMIZATION_MODE", k(opt, -1)),
        ]
    }

    /// Make the declarations of file `file` (and its package) the current context;
    /// returns the previous one for [`Checker::leave`].
    pub(super) fn enter_file(&mut self, file: usize) -> (usize, usize) {
        let prev = (self.cur_pkg, self.cur_file);
        self.cur_file = file;
        self.cur_pkg = self.file.file_pkg.get(file).map_or(0, |&p| p as usize);
        prev
    }

    pub(super) fn leave(&mut self, prev: (usize, usize)) {
        (self.cur_pkg, self.cur_file) = prev;
    }

    /// Whether the current file is the runner `vili test` generates (M7.5): it reads
    /// `core:testing`'s private expected-assertion state, as upstream's runner (part of
    /// that package) does. No source file can have its name: it does not end in `.odin`.
    fn in_test_runner(&self) -> bool {
        let Some(src) = &self.prog.source else { return false };
        let Some(&start) = self.file.file_starts.get(self.cur_file) else { return false };
        src.file_offset(start).1.ends_with(crate::loader::TEST_RUNNER_FILE)
    }

    /// A member `name` of package `pkg` (resolved on demand).
    /// `at_span` is the selector's position (upstream reports there).
    pub(super) fn pkg_member(&mut self, pkg: usize, name: &Name, at_span: Span) -> PResult<SymId> {
        let Some(&s) = self.pkg_scopes[pkg].get(&name.sym) else {
            let pname = self.nm(&self.file.packages[pkg].name).to_string();
            return err(at(at_span), Category::Undeclared, format!("'{}' is not declared by '{pname}'", self.nm(name)));
        };
        // A declaration another package cannot see (M7.5, upstream `is_entity_exported`;
        // found by M7's sweep of upstream tests).
        if pkg != self.cur_pkg && (self.not_exported.contains(&s) || self.nm(name) == "_") && !self.in_test_runner() {
            let pname = self.nm(&self.file.packages[pkg].name).to_string();
            return err(at(at_span), Category::InvalidOp, format!("'{}' is not exported by '{pname}'", self.nm(name)));
        }
        self.resolve_sym(s)?;
        Ok(s)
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
            ("i128", TypeId::int(IntTy::I128)),
            ("u128", TypeId::int(IntTy::U128)),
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
            ("typeid", TypeId::TYPEID),
            ("any", TypeId::ANY),
            ("cstring16", TypeId::CSTRING16),
            ("string16", TypeId::STRING16),
            ("f16", TypeId::F16),
            ("b8", TypeId::B8),
            ("b16", TypeId::B16),
            ("b32", TypeId::B32),
            ("b64", TypeId::B64),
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
        // Endian-specific, complex and quaternion types (M5).
        for (n, t) in TypeId::extra_types() {
            bind(self, n, SymKind::TypeName(t));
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
            ("offset_of_by_string", Builtin::OffsetOfByString),
            ("card", Builtin::Card),
            ("raw_data", Builtin::RawData),
            ("min", Builtin::Min),
            ("max", Builtin::Max),
            ("abs", Builtin::Abs),
            ("clamp", Builtin::Clamp),
            ("type_of", Builtin::TypeOf),
            ("typeid_of", Builtin::TypeidOf),
            ("type_info_of", Builtin::TypeInfoOf),
            ("real", Builtin::Component(0)),
            ("complex", Builtin::Complex),
            ("soa_zip", Builtin::SoaZip),
            ("soa_unzip", Builtin::SoaUnzip),
            ("quaternion", Builtin::Quaternion),
            ("imag", Builtin::Component(1)),
            ("jmag", Builtin::Component(2)),
            ("kmag", Builtin::Component(3)),
            ("conj", Builtin::Conj),
            ("swizzle", Builtin::Swizzle),
            ("expand_values", Builtin::ExpandValues),
            // `unreachable :: proc() -> !` (M5): lowered as `intrinsics.trap()`, as upstream
            // (`lb_emit_unreachable`: `llvm.trap`).
            ("unreachable", Builtin::Intr(super::intrinsics::Intr::Trap)),
        ] {
            bind(self, n, SymKind::Builtin(b));
        }
        for n in UNSUPPORTED_BUILTINS {
            bind(self, n, SymKind::Unsupported);
        }
        // Build constants (upstream `init_universal`), with the values of an
        // `odin build -o:none` executable for darwin/arm64 (M4).
        for (n, kind) in self.build_constants() {
            bind(self, n, kind);
        }
        self.scopes.push(scope);
    }
}
