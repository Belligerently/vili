//! Name resolution, constant evaluation and type checking.
//!
//! Modules (M3A): `scope` (symbols, scopes, universe), `decl` (declaration collection and
//! package-level resolution), `typeres` (type expressions), `stmt` (statements, termination),
//! `expr` (operands and operators), `convert` (implicit/explicit conversion, representability),
//! `consteval` (exact constant folding), `call` (procedure resolution).
//!
//! Output is a set of side tables keyed by `ExprId` (types, constant values,
//! resolved symbols, call targets) plus symbol / procedure / global tables. The
//! lowering pass reads these tables; it never re-derives a semantic fact.
//!
//! Rules and diagnostic positions were checked against the official compiler
//! (dev-2026-12); see docs/M1-SUBSET.md. Integer constants are folded at 128-bit
//! precision; anything beyond that is reported as unsupported instead of being
//! computed incorrectly.

use crate::ast::*;
use crate::bignum::{BigInt, Rat};
use crate::intern::{FxHashMap, FxHashSet, Sym};
use crate::source::{Category, Diag, PResult, Span};
use crate::types::{ConstVal, Core, FVal, IntTy, TypeId, TypeTable};
use std::cell::Cell;
use std::rc::Rc;

mod aggr;
mod args;
pub mod arrayops;
pub use args::{ArgSrc, Location};
pub use load::{FileAccess, FileDep};
mod attrs;
mod builtins;
mod call;
mod constagg;
mod consteval;
mod convert;
mod decl;
mod directive;
mod expr;
pub mod intrinsics;
pub mod limits;
pub mod load;
pub mod maps;
mod orexpr;
mod poly;
mod poly_record;
mod scope;
mod soa;
mod stmt;
pub mod typeinfo;
mod typeres;
mod whencycle;

use consteval::{fold_arith, fold_compare};

type Scope = FxHashMap<Sym, SymId>;

/// A polymorphic procedure literal declared in a procedure body (M5).
#[derive(Clone)]
struct NestedTemplate {
    lit: u32,
    name: Name,
    file: usize,
    /// The enclosing scopes without their variables (procedures do not capture).
    scopes: Vec<Scope>,
}

pub type SymId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Local,
    Global(usize),
    /// A foreign variable (M7): an index into `Checked::foreign_vars`.
    Foreign(usize),
}

#[derive(Clone, Debug)]
pub enum SymKind {
    Const {
        ty: TypeId,
        val: ConstVal,
    },
    TypeName(TypeId),
    /// A constant compound literal (`A :: [3]int{1, 2, 3}`): every use evaluates the
    /// literal `expr`, checked in instance context `inst` (M4).
    ConstExpr {
        ty: TypeId,
        expr: ExprId,
        inst: u32,
    },
    Var {
        ty: TypeId,
        storage: Storage,
        mutable: bool,
        is_param: bool,
    },
    Proc(usize),
    /// A procedure group `proc{a, b}`: candidate procedure indices (resolved per call).
    ProcGroup(Vec<usize>),
    /// A `foreign import` name: its declaration (M5.5; see `Output::foreign_import_libs`).
    ForeignLib(usize),
    /// A built-in procedure (`len`, `size_of`, ...).
    Builtin(Builtin),
    /// The predeclared `nil`.
    Nil,
    /// A predeclared Odin identifier outside the subset (e.g. `any`, `make`).
    Unsupported,
    /// Package-level declaration not yet resolved (index into `File::decls`).
    Pending(usize),
    /// An imported package (M4): index into the program's packages.
    Package(usize),
    /// The `base:intrinsics` pseudo-package.
    Intrinsics,
    /// The `base:builtin` pseudo-package.
    BuiltinPkg,
    /// A polymorphic record type `Name :: struct($T: typeid) {...}` (M5): index into
    /// `Checker::record_templates`; `Name(args)` instantiates it.
    RecordTemplate(usize),
    /// Resolution in progress (used to detect cycles).
    InProgress,
    /// A block's constant, type or procedure declaration not yet checked (M7: upstream
    /// `check_scope_decls` makes a block's constant declarations order-independent, so one
    /// may name another declared later). `depth` is the number of scopes and `lits` the
    /// number of deferred-literal lists in effect in that block: it is checked there.
    LocalPending {
        stmt: StmtId,
        depth: u32,
        lits: u32,
    },
}

#[derive(Clone, Debug)]
pub struct Symbol {
    /// None for predeclared names that do not occur in the source (never looked up).
    pub name: Option<Sym>,
    pub span: Span,
    pub kind: SymKind,
}

/// Built-in procedures Vili implements (M3B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Len,
    Cap,
    SizeOf,
    AlignOf,
    OffsetOf,
    /// `offset_of_by_string(T, "field")` (M7).
    OffsetOfByString,
    Card,
    /// M4.
    RawData,
    Min,
    Max,
    Abs,
    Clamp,
    TypeOf,
    /// `typeid_of(T)` (M4).
    TypeidOf,
    TypeInfoOf,
    /// `real`, `imag`, `jmag`, `kmag` (M5): component 0..4 of a complex or quaternion.
    Component(u8),
    /// `complex(re, im)` and `quaternion(w = .., x = .., y = .., z = ..)` (M7): run-time
    /// values (Vili has no complex or quaternion constants).
    Complex,
    Quaternion,
    /// `conj(x)` of a complex or quaternion value (M7, core:math/cmplx).
    Conj,
    /// `swizzle(x, indices..)` of an array or `#simd` vector (M7): a value.
    Swizzle,
    /// `expand_values(x)` (M7): the fields or elements of `x` as several values, like `**x`.
    ExpandValues,
    /// `soa_zip(slices..)` / `soa_unzip(s)` (M7).
    SoaZip,
    SoaUnzip,
    /// A `base:intrinsics` procedure (M4).
    Intr(intrinsics::Intr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cc {
    Odin,
    /// `"contextless"`: the Odin rules without the `context` parameter (M4).
    Contextless,
    C,
}

/// Which values a `deferred_*` procedure receives (M5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeferKind {
    In,
    Out,
    InOut,
    None,
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub name: String,
    pub link_name: String,
    pub cc: Cc,
    pub params: Vec<TypeId>,
    pub param_names: Vec<String>,
    pub param_syms: Vec<SymId>,
    /// Result types (empty: no result).
    pub results: Vec<TypeId>,
    /// Names of named results (empty when the results are unnamed).
    pub result_names: Vec<Name>,
    /// Symbols of named results, set when the body is checked.
    pub result_syms: Vec<SymId>,
    /// Machine-level signature (darwin arm64), computed once every type is complete.
    pub abi: Option<crate::abi::Lowered>,
    pub diverging: bool,
    pub c_vararg: bool,
    pub foreign: bool,
    pub export: bool,
    /// Index of the declaring `Decl::Proc` (None for foreign procedures).
    pub decl: Option<usize>,
    /// For a procedure literal (nested or anonymous, M4): its index in `File::procs`.
    pub lit: Option<u32>,
    /// Default value of each parameter (M4).
    pub defaults: Vec<Option<ExprId>>,
    /// The Odin variadic parameter (`..T`, a slice), if any (M4).
    pub variadic: Option<usize>,
    /// The procedure's type (M4: procedure values).
    pub ty: TypeId,
    /// `@(deferred_*=P)` (M5): after each call, `P` runs when the caller's scope closes.
    pub deferred: Option<(DeferKind, usize)>,
    /// The instance context its body is checked and lowered in (see [`Checked::inst`]).
    pub inst: u32,
    /// A non-"odin" procedure that needs a `context`: it creates one on entry (M4).
    pub gen_ctx: bool,
    /// `#optional_ok`/`#optional_allocator_error`: the second result may be dropped.
    pub optional_second: bool,
    /// The procedures and globals its body refers to (M4).
    pub deps: Vec<Dep>,
    /// A polymorphic template (never lowered; calls use instances) (M4).
    pub poly: bool,
    /// For an instance of a template: its polymorphic bindings (M4).
    pub instance: Option<Rc<FxHashMap<Sym, SymId>>>,
    pub span: Span,
    /// Package that declares the procedure.
    pub pkg: usize,
    /// `@(disabled=true)`: calls to it are removed (M4).
    pub disabled: bool,
    /// The body has been checked (library procedures are checked only when reached).
    pub body_checked: bool,
    /// A foreign `llvm.aarch64.*` intrinsic that calls expand inline (M7.5).
    pub target_op: Option<crate::check::intrinsics::TargetOp>,
    /// `@(enable_target_feature=...)` and `#force_inline` (M7.5: a caller of an inlined
    /// procedure must enable its features).
    pub features: Option<String>,
    pub force_inline: bool,
}

#[derive(Clone, Debug)]
pub struct GlobalInfo {
    pub name: String,
    pub link_name: String,
    pub ty: TypeId,
    pub init: Option<ConstVal>,
    /// A constant aggregate initializer (a compound literal), serialized into static
    /// data by the lowering, with the instance context it was checked in (M4).
    pub init_expr: Option<(ExprId, u32)>,
    /// `@(thread_local)` (M4).
    pub thread_local: bool,
    /// A non-constant initializer: code run at startup, in `Checked::global_init_order`
    /// (upstream `__$startup_runtime`), with its instance context (M4).
    pub dyn_init: Option<(ExprId, u32)>,
    /// The procedures and globals the initializer refers to (M4).
    pub deps: Vec<Dep>,
    /// Source offset of a package-level declaration (None for `@(static)` locals).
    pub decl_off: Option<u32>,
}

/// A reference from checked code to a procedure or global variable (upstream
/// `DeclInfo.deps`), for the global initialization order (M4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dep {
    Proc(usize),
    Global(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallTarget {
    Proc(usize),
    /// A call through a procedure value of this procedure type (M4).
    Indirect(TypeId),
    Convert(TypeId),
    Builtin(Builtin),
}

/// Parameter information of a procedure type (M4).
#[derive(Clone, Debug, Default)]
pub struct ProcTypeInfo {
    pub names: Vec<String>,
    pub defaults: Vec<Option<ExprId>>,
    pub variadic: Option<usize>,
}

/// How a selector expression `x.name` resolves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Field `index` of the struct (or raw union) `x` denotes; `deref` when `x` is a
    /// pointer to it.
    Field { index: u32, deref: bool },
    /// A field the compiler defines at byte offset `off`: `allocator` of a dynamic array
    /// or map (upstream `lookup_field_with_selection`).
    Builtin { off: u32, deref: bool },
    /// A field promoted through a `using` pointer field (M5, `using arena: ^Arena`): the
    /// pointer at byte `ptr_off` of `x`'s struct is loaded, and the field is at `off` in
    /// the struct it points to.
    UsingPtr { ptr_off: u32, off: u32, deref: bool },
    /// A swizzle of two to four elements of an array (`v.xy`, `c.bgr`): element `i` of the
    /// result is element `indices >> 2*i & 3` of `x` (upstream `swizzle_indices`).
    Swizzle { indices: u8, count: u8, deref: bool },
    /// Column `index` of an `#soa` slice or dynamic array (M7): the slice of its `len`
    /// elements.
    SoaColumn { index: u32, deref: bool },
    /// Field `index` of the `bit_field` of type `bt` at byte `off` of what `x` denotes (M7;
    /// `off` is not 0 for a struct's `using` bit_field field): its bits, read and written in
    /// place; it has no address.
    BitField { index: u32, deref: bool, off: u32, bt: TypeId },
}

pub struct Checked {
    /// The type table: every `TypeId` below is an index into it.
    pub tt: TypeTable,
    /// Type of every expression, indexed by `ExprId`.
    pub types: Vec<TypeId>,
    /// Constant value of an expression: index into `const_pool`, 0 for none (M3A: 4 bytes
    /// per expression instead of 64 for `Option<ConstVal>`).
    const_ix: Vec<u32>,
    const_pool: Vec<ConstVal>,
    /// Symbol an identifier expression resolves to, `NO_SYM` for none.
    idents: Vec<u32>,
    /// Call target of each call expression (sparse: only calls have one).
    calls: FxHashMap<u64, CallTarget>,
    /// The polymorphic instance whose body or signature is being checked or lowered
    /// (0: none). Expressions of a template are checked once per instance, so their
    /// results are keyed by (instance, expression) (M4).
    pub inst: Cell<u32>,
    inst_types: FxHashMap<u64, TypeId>,
    inst_consts: FxHashMap<u64, u32>,
    inst_idents: FxHashMap<u64, u32>,
    pub syms: Vec<Symbol>,
    pub procs: Vec<ProcInfo>,
    pub globals: Vec<GlobalInfo>,
    pub foreign_libs: Vec<String>,
    /// The `foreign_libs` entries of each `foreign import` declaration (by declaration),
    /// and the declaration whose library each foreign procedure comes from: a library is
    /// linked only when a procedure of its is used, as upstream links only the libraries of
    /// its dependency set (M5.5: `base:runtime` imports `Kernel32.lib` on every target).
    pub foreign_import_libs: FxHashMap<usize, Vec<usize>>,
    pub foreign_proc_import: FxHashMap<usize, usize>,
    /// The `@(extra_linker_flags)` of each `foreign import` declaration, split at
    /// whitespace (M5.5 hardening).
    pub foreign_import_flags: FxHashMap<usize, Vec<String>>,
    /// `@(require) foreign import` declarations: linked even when no procedure of theirs is
    /// used (upstream adds them to the dependency set unconditionally).
    pub foreign_import_required: Vec<usize>,
    /// `@(init)` and `@(fini)` procedures, in declaration-check order (M4).
    pub init_procs: Vec<usize>,
    pub fini_procs: Vec<usize>,
    /// Runtime procedures the generated code calls, by name (M4).
    pub runtime_procs: FxHashMap<&'static str, usize>,
    /// Calls of `#optional_ok`/`#optional_allocator_error` procedures typed as their first
    /// result (M4).
    pub optional_calls: FxHashSet<u64>,
    /// Diverging right operands of `or_else` (a `-> !` call, `panic`, `trap`), parentheses
    /// stripped: they give no value and end the block (M7.5, MR-13).
    pub diverging_exprs: FxHashSet<u64>,
    /// With the runtime: the source position (file, line, column) reported by the bounds
    /// check of each index expression (keyed by the index operand) and slice expression
    /// (keyed by the slice, at its `[`) (M4, upstream `lb_set_file_line_col`).
    pub check_locs: FxHashMap<u64, (Rc<str>, i32, i32)>,
    /// `-no-bounds-check` (M6.5): no index or slice checks anywhere, `#bounds_check`
    /// included (upstream `lb_bounds_check_disabled`).
    pub no_bounds_check: bool,
    /// Package-level globals in initialization order (upstream
    /// `calculate_global_init_order`): dependencies first, then source order (M4).
    pub global_init_order: Vec<usize>,
    /// The runtime's `Context` type, once used (M4).
    pub context_ty: Option<TypeId>,
    /// Whether `intrinsics.__entry_point` is used (M4: the runtime's `main`).
    pub uses_entry_point: bool,
    /// Argument sources of each procedure call, by call expression (M4).
    pub call_args: FxHashMap<u64, Vec<ArgSrc>>,
    /// Procedure literal expressions with a body: their procedure (M4).
    pub proc_lits: FxHashMap<u64, usize>,
    /// Parameter names, defaults and variadic index of procedure types, for calls through
    /// procedure values (M4; the first declaration of a structurally identical type wins).
    pub proc_types: FxHashMap<TypeId, Rc<ProcTypeInfo>>,
    /// Symbol declared by each local name, keyed by the name's span start (unique per
    /// declared name within one file; a per-compilation key, never persisted).
    pub decl_syms: FxHashMap<u64, SymId>,
    pub main_proc: usize,
    /// Selector resolution, keyed by the selector expression's id.
    pub selections: FxHashMap<u64, Selection>,
    /// Swizzles of an addressable array (upstream `Addressing_SwizzleVariable`): valid
    /// assignment targets, though not addressable (M5.5).
    pub swizzle_vars: FxHashSet<u64>,
    /// Comparisons of two `cstring`s (not against `nil`), by expression key, with the
    /// runtime procedure that performs them (upstream `cstring_eq`...; M5.5).
    pub cstring_cmps: FxHashMap<u64, &'static str>,
    /// `--check-all` (M5.5): declarations that use an unsupported feature, each with its
    /// diagnostic. When there are any, checking stops after the procedure bodies and the
    /// program is not lowered.
    pub unchecked: Vec<Diag>,
    /// Field index of each `name = value` element of a struct compound literal, keyed by
    /// the element's id.
    pub field_elems: FxHashMap<u64, u32>,
    /// Positional structure literal elements that are calls with several results, filling
    /// the fields from their `field_elems` index on (M5.5 hardening).
    pub multi_elems: FxHashSet<u64>,
    /// Named structure literal elements setting a field reached through `using` fields:
    /// its byte offset and type (M5.5 hardening).
    pub promoted_elems: FxHashMap<u64, (u64, TypeId)>,
    /// Struct literal elements naming a field of a `using` bit_field field (M7, core:rexcode
    /// `Instruction{length = ..}`): (that field's offset, its bit_field type, field index).
    pub promoted_bits: FxHashMap<u64, (u64, TypeId, u32)>,
    /// `B :: distinct A` with `A` a named type: B → A (M5.5 hardening: a distinct copy of a
    /// record satisfies a `$T/A` specialization).
    pub distinct_of: FxHashMap<TypeId, TypeId>,
    /// M5: the number of consecutive indices a ranged array-literal element (`lo..=hi = v`)
    /// covers, starting at its `field_elems` index; absent for a single index.
    pub field_ranges: FxHashMap<u64, u32>,
    /// Variables whose address is taken (`&x`): they live in memory.
    pub addr_taken: FxHashSet<SymId>,
    /// Element types of typed `#c_vararg ..T` parameters, by procedure (M5).
    pub c_vararg_elems: FxHashMap<usize, TypeId>,
    /// The variable a type-switch clause declares, keyed by the clause's span start.
    pub clause_syms: FxHashMap<u64, SymId>,
    /// Type assertions used in the two-value form `v, ok := u.(T)`, and map indexes in
    /// the form `v, ok := m[k]`.
    pub ok_asserts: FxHashSet<u64>,
    /// Type switch operands that are pointers to the union or `any` switched on (M7).
    pub switch_derefs: FxHashSet<u64>,
    /// Selectors of a field through an `#soa` pointer (`p.x`, M7.5).
    pub soa_ptr_sels: FxHashSet<u64>,
    /// The element variables of `for &v in` over an `#soa` array, and the array type
    /// (M7.5): `&v` is an `#soa` pointer.
    pub soa_ref_vars: FxHashMap<SymId, TypeId>,
    /// The link name of each foreign variable (`foreign lib { name: T }`; M7).
    pub foreign_vars: Vec<String>,
    /// Every compile-time file access (`#load`, `#exists`, `#load_directory`; M7), for
    /// `-export-dependencies` and future incremental compilation.
    pub file_deps: Vec<FileDep>,
    /// The value of each `#location(..)` expression (M7), by expression key.
    pub locations: FxHashMap<u64, Location>,
    /// `#load(..) or_else y` whose file could not be read and whose `y` is a constant
    /// compound literal (M7): the expression is `y`.
    pub load_fallbacks: FxHashSet<u64>,
    /// The files of each `#load_directory(..)` expression (M7): the
    /// `runtime.Load_Directory_File` type and (name, contents) in order.
    pub load_dirs: FxHashMap<u64, (TypeId, LoadedFiles)>,
    /// Warnings (M7): (source offset, message), reported when the program compiles.
    pub warnings: Vec<(u32, String)>,
    /// The implicit first argument of each selector call `x->f(..)` (M7), keyed by the
    /// `ArrowArg` expression; [`ArrowArg::ReceiverByAddr`] is keyed by `x` itself.
    pub arrow_args: FxHashMap<u64, ArrowArg>,
    /// M5: `for a, b in f()` over a call whose last result is a boolean (the iterator
    /// form), keyed by the iterated expression.
    pub iter_calls: FxHashSet<u64>,
    /// M5: the iterated expressions of `#reverse for` loops.
    pub reverse_loops: FxHashSet<u64>,
    /// M7: `for e, i in Enum`, over an enum type's values, keyed by the iterated expression.
    pub enum_iters: FxHashSet<u64>,
    /// `for x in d` over a dynamic array value that is not addressable (a parameter, a call
    /// result): iterated over a copy of its header (M5.5, `core:encoding/xml`).
    pub dyn_array_values: FxHashSet<u64>,
    /// The union operands of type assertions that are addressable (M5.5: `&u.(T)` points
    /// into them).
    pub addressable_asserts: FxHashSet<u64>,
    /// Map index expressions `m[k]` (M4).
    pub map_index: FxHashSet<u64>,
    /// The location passed to `runtime.__dynamic_map_set` for each map insertion target,
    /// and to the runtime by each dynamic array or map literal (M7, keyed by the literal).
    pub map_locs: FxHashMap<u64, Rc<Location>>,
    /// Types whose run-time type information is needed (M4; `typeinfo.rs`).
    pub type_info_types: FxHashSet<TypeId>,
    /// Addressable operands converted to `any`, which refers to them in place.
    pub any_refs: FxHashSet<u64>,
    /// Where each named type is declared (its `Type_Info_Named`).
    pub named_decls: FxHashMap<TypeId, typeinfo::NamedDecl>,
    /// `type_info_of(T)` calls with a constant type, keyed by call.
    pub type_info_consts: FxHashMap<u64, TypeId>,
    /// The `runtime.type_table` entries (with the runtime).
    pub rtti: Option<typeinfo::Rtti>,
}

#[derive(Clone, Debug)]
enum OpKind {
    Value,
    NoValue,
    TypeExpr(TypeId),
    /// A polymorphic record type before instantiation (M5).
    RecordTemplate(usize),
    ProcRef,
    Builtin(Builtin),
    /// Several results of one call.
    Tuple(Rc<[TypeId]>),
}

#[derive(Clone, Debug)]
struct Operand {
    ty: TypeId,
    val: Option<ConstVal>,
    kind: OpKind,
    /// The operand denotes a memory location (`&x` is allowed, assignment if mutable).
    addr: bool,
}

impl Operand {
    fn value(ty: TypeId, val: Option<ConstVal>) -> Operand {
        Operand { ty, val, kind: OpKind::Value, addr: false }
    }
    fn place(ty: TypeId) -> Operand {
        Operand { ty, val: None, kind: OpKind::Value, addr: true }
    }
    fn invalid() -> Operand {
        Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Value, addr: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BreakKind {
    Loop,
    Switch,
    /// A labeled `if` or block: only `break label` may target it.
    Block,
}

#[derive(Clone, Debug)]
struct Breakable {
    label: Option<Sym>,
    kind: BreakKind,
}

fn err<T>(span: Span, cat: Category, msg: impl Into<String>) -> PResult<T> {
    Err(Diag::new(span, cat, msg))
}

/// Is `t` a 128-bit integer type?
fn is_wide(t: TypeId) -> bool {
    t.int_ty().is_some_and(|i| i.is_wide())
}

/// Refuse an operation Vili does not implement for 128-bit integers yet.
fn no_wide<T>(span: Span, what: &str) -> PResult<T> {
    err(at(span), Category::Unsupported, format!("{what} of 128-bit integers is not supported by Vili yet"))
}

fn at(span: Span) -> Span {
    Span { lo: span.lo, hi: span.lo + 1 }
}

/// The closing parenthesis of the call spanning `span`: upstream reports wrong argument counts
/// of builtins and directives there.
fn close_paren(span: Span) -> Span {
    at(Span { lo: span.hi.saturating_sub(1).max(span.lo), hi: span.hi })
}

const UNSUPPORTED_BUILTINS: &[&str] = &["make", "new", "delete", "free", "append", "copy", "panic", "assert"];

const NO_SYM: u32 = u32::MAX;

/// The (name, contents) of the files of one `#load_directory(..)`, in order (M7).
pub type LoadedFiles = Rc<[(Rc<str>, Rc<[u8]>)]>;

impl Checked {
    /// The literal (signature and body) of procedure `pid`.
    pub fn proc_lit<'f>(&self, file: &'f File, pid: usize) -> Option<&'f ProcLit> {
        let p = &self.procs[pid];
        match (p.decl, p.lit) {
            (_, Some(i)) => Some(&file.procs[i as usize]),
            (Some(di), None) => match &file.decls[di] {
                Decl::Proc { lit, .. } => Some(lit),
                _ => None,
            },
            _ => None,
        }
    }

    /// The key of a sparse side table entry for expression or position `x`, in the current
    /// instance context.
    pub fn key(&self, x: u32) -> u64 {
        (self.inst.get() as u64) << 32 | x as u64
    }
    /// The type of expression `e`.
    pub fn ty(&self, e: ExprId) -> TypeId {
        match self.inst.get() {
            0 => self.types[e.index()],
            _ => self.inst_types.get(&self.key(e.0)).copied().unwrap_or(TypeId::INVALID),
        }
    }
    pub(crate) fn set_ty(&mut self, e: ExprId, t: TypeId) {
        match self.inst.get() {
            0 => self.types[e.index()] = t,
            _ => {
                self.inst_types.insert(self.key(e.0), t);
            }
        }
    }
    /// Types of expressions checked in instances (for layout checks).
    pub(crate) fn inst_types(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.inst_types.values().copied()
    }
    pub fn const_of(&self, e: ExprId) -> Option<&ConstVal> {
        let ix = match self.inst.get() {
            0 => self.const_ix[e.index()],
            _ => self.inst_consts.get(&self.key(e.0)).copied().unwrap_or(0),
        };
        match ix {
            0 => None,
            i => Some(&self.const_pool[i as usize]),
        }
    }
    pub(crate) fn set_const(&mut self, e: ExprId, v: Option<ConstVal>) {
        if self.inst.get() != 0 {
            let k = self.key(e.0);
            match v {
                None => {
                    self.inst_consts.remove(&k);
                }
                Some(v) => {
                    let i = u32::try_from(self.const_pool.len()).expect("constant pool overflow");
                    self.const_pool.push(v);
                    self.inst_consts.insert(k, i);
                }
            }
            return;
        }
        let slot = &mut self.const_ix[e.index()];
        match (v, *slot) {
            (None, _) => *slot = 0,
            (Some(v), 0) => {
                *slot = u32::try_from(self.const_pool.len()).expect("constant pool overflow");
                self.const_pool.push(v);
            }
            (Some(v), i) => self.const_pool[i as usize] = v,
        }
    }
    pub fn ident(&self, e: ExprId) -> Option<SymId> {
        let s = match self.inst.get() {
            0 => self.idents[e.index()],
            _ => self.inst_idents.get(&self.key(e.0)).copied().unwrap_or(NO_SYM),
        };
        match s {
            NO_SYM => None,
            s => Some(s as SymId),
        }
    }
    pub(crate) fn set_ident(&mut self, e: ExprId, s: SymId) {
        let s = u32::try_from(s).ok().filter(|&s| s != NO_SYM).expect("symbol table overflow");
        match self.inst.get() {
            0 => self.idents[e.index()] = s,
            _ => {
                self.inst_idents.insert(self.key(e.0), s);
            }
        }
    }
    pub fn call(&self, e: ExprId) -> Option<CallTarget> {
        self.calls.get(&self.key(e.0)).copied()
    }
    pub(crate) fn set_call(&mut self, e: ExprId, t: CallTarget) {
        self.calls.insert(self.key(e.0), t);
    }
}

/// How the implicit first argument of a selector call `x->f(..)` is passed (M7; named in
/// M7.5, MR-08: the checker and lowering used the numbers 0-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowArg {
    /// `x` itself.
    Value,
    /// `x^`.
    Deref,
    /// `&x`.
    AddrOf,
    /// Recorded on `x` itself when the argument is `&x`: the receiver is evaluated by
    /// address for the callee too.
    ReceiverByAddr,
}

/// What the checker needs to know about a program besides its syntax (M4).
#[derive(Clone, Debug, Default)]
pub struct ProgramInfo {
    /// Target of each `import` declaration (by declaration index).
    pub imports: FxHashMap<u32, crate::loader::ImportTarget>,
    /// Per package: whether it is a library package (from a collection), whose
    /// declarations are checked only when the program reaches them.
    pub library: Vec<bool>,
    /// The `base:runtime` package, in runtime mode.
    pub runtime: Option<usize>,
    /// The program text (for `#file`, `#line` and `#caller_location`).
    pub source: Option<Rc<crate::source::SourceFile>>,
    /// Directory of each package (orders packages, as upstream's full paths do).
    pub pkg_dirs: Vec<String>,
    /// The Odin root directory, ending in `/` (upstream `ODIN_ROOT`).
    pub odin_root: String,
    /// `-define:NAME=value` (M5.5).
    pub defines: Vec<(String, String)>,
    /// The entry point procedure of the initial package: `main`, or the generated test
    /// runner in `vili test` mode (M5.5).
    pub entry: Option<String>,
    /// `--check-all` (M5.5).
    pub check_all: bool,
    /// `-no-entry-point` (M5.5).
    pub no_entry_point: bool,
    /// `-disable-assert` (M5.5).
    pub disable_assert: bool,
    /// `-no-bounds-check` (M6.5).
    pub no_bounds_check: bool,
    /// `-dynamic-literals` (M7).
    pub dynamic_literals: bool,
    /// File-scope `when`s whose branch is decided by a cycle search (M5.5 hardening):
    /// (declaration index, branch taken).
    pub forced_whens: Vec<(usize, bool)>,
    /// A trial of a `when` cycle's branches (its members): only the file-scope
    /// declarations are collected, then the choice is judged (`whencycle`).
    pub when_trial: Option<Vec<usize>>,
    /// `-collection:name=path` (M7, for `#load("name:path")`): absolute directories.
    pub collections: Vec<(String, String)>,
}

impl ProgramInfo {
    pub fn of(p: &crate::loader::Program) -> ProgramInfo {
        // Library packages: those of the `base:`, `core:` and `vendor:` collections, other
        // than the initial package (M5: before, any package under the Odin root was one,
        // so an initial package such as `tests/issues/X` was resolved on demand and its
        // `main` was never declared).
        let root = p.options.odin_root.canonicalize().ok();
        let library = p
            .packages
            .iter()
            .map(|k| {
                k.kind != crate::loader::PackageKind::Init
                    && root.as_ref().is_some_and(|r| ["base", "core", "vendor"].iter().any(|c| k.dir.starts_with(r.join(c))))
            })
            .collect();
        let pkg_dirs = p.packages.iter().map(|k| k.dir.to_string_lossy().to_string()).collect();
        // Upstream `ODIN_ROOT`: the absolute root directory with a trailing separator.
        let mut odin_root = p.options.odin_root.canonicalize().unwrap_or_else(|_| p.options.odin_root.clone()).to_string_lossy().into_owned();
        if !odin_root.ends_with('/') {
            odin_root.push('/');
        }
        ProgramInfo {
            imports: p.imports.clone(),
            library,
            runtime: p.runtime,
            source: Some(Rc::new(p.source.clone())),
            pkg_dirs,
            odin_root,
            defines: p.options.defines.clone(),
            entry: p.options.test.then(|| crate::loader::TEST_ENTRY.to_string()),
            check_all: p.options.check_all,
            no_entry_point: p.options.no_entry_point,
            disable_assert: p.options.disable_assert,
            no_bounds_check: p.options.no_bounds_check,
            dynamic_literals: p.options.dynamic_literals,
            forced_whens: Vec::new(),
            when_trial: None,
            collections: p
                .options
                .collections
                .iter()
                .map(|(n, d)| (n.clone(), d.canonicalize().unwrap_or_else(|_| d.clone()).to_string_lossy().into_owned()))
                .collect(),
        }
    }
}

/// Check a single package (no imports).
pub fn check(file: &File) -> PResult<Checked> {
    check_program(file, &ProgramInfo { library: vec![false; file.packages.len().max(1)], ..Default::default() })
}

pub fn check_program(file: &File, prog: &ProgramInfo) -> PResult<Checked> {
    let mut c = new_checker(file, prog);
    c.run()?;
    Ok(c.out)
}

fn new_checker<'a>(file: &'a File, prog: &ProgramInfo) -> Checker<'a> {
    let n = file.expr_count();
    let npkg = file.packages.len().max(1);
    Checker {
        callee_views: FxHashMap::default(),
        load_cache: FxHashMap::default(),
        file,
        prog: prog.clone(),
        pkg_scopes: vec![Scope::default(); npkg],
        file_scopes: vec![Scope::default(); file.file_starts.len().max(1)],
        cur_pkg: 0,
        cur_file: 0,
        work: Vec::new(),
        field_spans: FxHashMap::default(),
        const_variant_elems: FxHashSet::default(),
        file_asserts: Vec::new(),
        foreign_path_exprs: Vec::new(),
        foreign_syms: FxHashMap::default(),
        in_progress_decls: FxHashMap::default(),
        reresolving: Vec::new(),
        intrinsic_syms: FxHashMap::default(),
        intrinsic_types: FxHashMap::default(),
        poly_instances: FxHashMap::default(),
        instance_bindings: FxHashMap::default(),
        file_deps_seen: FxHashSet::default(),
        inst_depth: FxHashMap::default(),
        record_depth: 0,
        nested_depth: 0,
        instantiating: false,
        record_templates: Vec::new(),
        record_instances: FxHashMap::default(),
        record_instance_of: FxHashMap::default(),
        record_body: false,
        nested_templates: FxHashMap::default(),
        foreign_links: FxHashMap::default(),
        next_inst: 1,
        deferred_lits: Vec::new(),
        local_consts: FxHashMap::default(),
        const_aggs: FxHashMap::default(),
        not_exported: FxHashSet::default(),
        deferred_calls: Vec::new(),
        poly_score: 0,
        dep_stack: Vec::new(),
        out: Checked {
            tt: TypeTable::new(),
            types: vec![TypeId::INVALID; n],
            const_ix: vec![0; n],
            // Slot 0 is the "no value" index; its contents are never read.
            const_pool: vec![ConstVal::Bool(false)],
            idents: vec![NO_SYM; n],
            calls: FxHashMap::default(),
            inst: Cell::new(0),
            inst_types: FxHashMap::default(),
            inst_consts: FxHashMap::default(),
            inst_idents: FxHashMap::default(),
            syms: Vec::new(),
            procs: Vec::new(),
            globals: Vec::new(),
            foreign_libs: Vec::new(),
            foreign_import_flags: FxHashMap::default(),
            foreign_import_libs: FxHashMap::default(),
            foreign_proc_import: FxHashMap::default(),
            foreign_import_required: Vec::new(),
            init_procs: Vec::new(),
            fini_procs: Vec::new(),
            runtime_procs: FxHashMap::default(),
            call_args: FxHashMap::default(),
            context_ty: None,
            global_init_order: Vec::new(),
            check_locs: FxHashMap::default(),
            no_bounds_check: prog.no_bounds_check,
            optional_calls: FxHashSet::default(),
            diverging_exprs: FxHashSet::default(),
            uses_entry_point: false,
            proc_lits: FxHashMap::default(),
            proc_types: FxHashMap::default(),
            decl_syms: FxHashMap::default(),
            main_proc: 0,
            selections: FxHashMap::default(),
            swizzle_vars: FxHashSet::default(),
            cstring_cmps: FxHashMap::default(),
            unchecked: Vec::new(),
            field_elems: FxHashMap::default(),
            multi_elems: FxHashSet::default(),
            promoted_elems: FxHashMap::default(),
            promoted_bits: FxHashMap::default(),
            distinct_of: FxHashMap::default(),
            field_ranges: FxHashMap::default(),
            addr_taken: FxHashSet::default(),
            c_vararg_elems: FxHashMap::default(),
            clause_syms: FxHashMap::default(),
            ok_asserts: FxHashSet::default(),
            switch_derefs: FxHashSet::default(),
            soa_ptr_sels: FxHashSet::default(),
            soa_ref_vars: FxHashMap::default(),
            foreign_vars: Vec::new(),
            file_deps: Vec::new(),
            locations: FxHashMap::default(),
            load_fallbacks: Default::default(),
            load_dirs: FxHashMap::default(),
            warnings: Vec::new(),
            arrow_args: FxHashMap::default(),
            iter_calls: FxHashSet::default(),
            reverse_loops: FxHashSet::default(),
            enum_iters: FxHashSet::default(),
            dyn_array_values: FxHashSet::default(),
            addressable_asserts: FxHashSet::default(),
            map_index: FxHashSet::default(),
            map_locs: FxHashMap::default(),
            type_info_types: FxHashSet::default(),
            any_refs: FxHashSet::default(),
            named_decls: FxHashMap::default(),
            type_info_consts: FxHashMap::default(),
            rtti: None,
        },
        scopes: Vec::new(),
        breakables: Vec::new(),
        cur_proc: None,
        inline_call: None,
        pending_features: None,
        no_bc: false,
        scope_lo: Vec::new(),
        or_breaks: Vec::new(),
        poly_pointee: 0,
        linker_flag_exprs: Vec::new(),
        named_types: Vec::new(),
        defer_depth: 0,
        forced_whens: prog.forced_whens.iter().copied().collect(),
        when_owner: None,
        when_used: Cell::new(0),
        trial_consistent: false,
    }
}

struct Checker<'a> {
    /// Argument-checking views of procedures, built once per procedure (M6.5: building one
    /// per call cloned the parameter lists and names every time).
    callee_views: FxHashMap<usize, std::rc::Rc<args::CalleeView>>,
    /// Compile-time file accesses, cached by resolved path (M7, `load`).
    load_cache: FxHashMap<String, load::LoadEntry>,
    file: &'a File,
    prog: ProgramInfo,
    /// Package-level names of each package.
    pkg_scopes: Vec<Scope>,
    /// File-scoped names of each file (imports and foreign imports).
    file_scopes: Vec<Scope>,
    /// Package and file whose declarations are being checked (lookups use their scopes).
    cur_pkg: usize,
    cur_file: usize,
    /// Library procedures reached but not yet checked.
    work: Vec<usize>,
    /// Where each field of a struct or bit_field type is declared, by the named type (or
    /// the literal's type when it has no name): the position upstream reports a name made
    /// ambiguous by a `using` field at (M7.5). Identical anonymous literals share a type;
    /// the first one's positions are kept.
    field_spans: FxHashMap<TypeId, std::rc::Rc<[Span]>>,
    /// Union and `any` elements of constant aggregates (`UA[0]`): constants upstream, but
    /// read from the constant's data by Vili, which has no constant union values (M7.5).
    const_variant_elems: FxHashSet<u64>,
    out: Checked,
    /// `scopes[0]` is the universe; the rest are the local scopes of the procedure
    /// being checked (innermost last).
    scopes: Vec<Scope>,
    breakables: Vec<Breakable>,
    /// The procedure whose body is being checked.
    cur_proc: Option<usize>,
    /// `#force_inline`/`#force_no_inline` on the call being checked (M7.5).
    inline_call: Option<bool>,
    /// `@(enable_target_feature)` of the local procedure constant being declared (M7.5).
    pending_features: Option<String>,
    /// Bounds checks are off in the code being checked (`#no_bounds_check` on the
    /// procedure or an enclosing statement; M6.5, upstream `StateFlag_no_bounds_check`):
    /// constant indices into non-constant operands are then not range-checked.
    no_bc: bool,
    /// Source offsets of the open blocks of that body (canonical names of local types).
    scope_lo: Vec<u32>,
    /// Offsets of the `or_break` expressions of the procedure body being checked: a
    /// statement containing one may leave its loop (upstream `ViralStateFlag_ContainsOrBreak`).
    or_breaks: Vec<u32>,
    /// Depth of pointer patterns `poly_match` is inside (`^T`, `[^]T`).
    poly_pointee: u32,
    /// `@(extra_linker_flags)` values of `foreign import`s, evaluated after the `when`s.
    linker_flag_exprs: Vec<(usize, ExprId)>,
    /// File-scope `when`s with a decided branch (`whencycle`).
    forced_whens: FxHashMap<usize, bool>,
    /// During a `when` trial's evaluation of a condition: the cycle member declaring each
    /// name (by the offset of its name), and the members whose names were used.
    when_owner: Option<FxHashMap<u32, usize>>,
    when_used: Cell<u32>,
    /// The judgement of a `when` trial.
    trial_consistent: bool,
    /// File-scope `#assert` declarations, checked once every declaration is known.
    file_asserts: Vec<usize>,
    /// Constant-expression paths of `foreign import x { ... }` (declaration, expression),
    /// evaluated once every package-level name is declared (upstream
    /// `check_foreign_import_fullpaths`).
    foreign_path_exprs: Vec<(usize, ExprId)>,
    /// Foreign-block items by symbol: (declaration, item path), resolved on demand.
    foreign_syms: FxHashMap<SymId, (usize, Vec<usize>)>,
    /// The declaration of each package-level symbol being resolved (M5: a type alias
    /// referred to from inside its own value, see `Checker::reresolve_alias`).
    in_progress_decls: FxHashMap<SymId, usize>,
    /// Type aliases being re-resolved (`Checker::reresolve_alias`), to detect real cycles.
    reresolving: Vec<SymId>,
    /// Symbols of the `base:intrinsics` procedures used so far (M4).
    intrinsic_syms: FxHashMap<Sym, SymId>,
    /// The enum types `base:intrinsics` declares, by name, created on first use (M7: the
    /// atomics name `Atomic_Memory_Order` without the program naming it).
    /// The types `base:intrinsics` declares (`Atomic_Memory_Order`, `c_va_list`, ...), one
    /// per program (M7.5, MR-09: named `intrinsic_enums` while it held a struct too).
    intrinsic_types: FxHashMap<&'static str, TypeId>,
    /// Instances of polymorphic procedures by (template, bindings) (M4).
    poly_instances: FxHashMap<(usize, String), usize>,
    /// Debug builds (M7.5, INVARIANTS §9 item 7): the bindings behind each instance key of
    /// `poly_instances` and `record_instances` (`false` = procedure, `true` = record), to
    /// check that equal keys come only from equal bindings.
    instance_bindings: FxHashMap<(bool, usize, String), poly::Bindings>,
    /// The entries of `Checked::file_deps`, for constant-time deduplication (M7.5, MR-28:
    /// a linear search per `#load`).
    file_deps_seen: FxHashSet<load::FileDep>,
    /// Instantiation depth of each polymorphic procedure instance (M5.5, audit A-04):
    /// a call in an instance's body creates instances one level deeper.
    inst_depth: FxHashMap<usize, u32>,
    /// Polymorphic record instantiations in progress (M5.5, audit A-03).
    record_depth: u32,
    /// Depth of the nested-template instance whose body is being checked (checked at once,
    /// before its depth is recorded in `inst_depth`).
    nested_depth: u32,
    /// A template's signature is being resolved for an instance.
    instantiating: bool,
    /// Polymorphic record types (M5) and their instances.
    record_templates: Vec<poly_record::RecordTemplate>,
    record_instances: FxHashMap<(usize, String), TypeId>,
    /// For each record instance: its template and bindings.
    record_instance_of: FxHashMap<TypeId, (usize, poly::Bindings)>,
    /// The next type literal is the body of a record instance (its parameters are bound).
    record_body: bool,
    /// M5: polymorphic procedures declared inside a procedure body, by template id: the
    /// scopes (constants, types, procedures) they see and the file they are declared in.
    nested_templates: FxHashMap<usize, NestedTemplate>,
    /// Procedure type of each foreign link name declared so far (M5: a redeclaration must
    /// have an identical type, upstream `check_foreign_procedure`).
    /// Foreign procedures by link name: their type and `#c_vararg` element (`None` for
    /// `..any` or none), which `ProcSig` does not record (M7).
    foreign_links: FxHashMap<String, (TypeId, Option<TypeId>)>,
    /// The next instance context id.
    next_inst: u32,
    /// Per open block: named local procedures whose bodies are checked at its end.
    deferred_lits: Vec<Vec<(usize, &'a ProcLit)>>,
    /// The symbols of block constants declared ahead of their statements (M7), by the
    /// position of the declared name.
    local_consts: FxHashMap<u32, SymId>,
    /// Index and selector expressions that denote a constant compound literal nested in a
    /// constant aggregate: the literal and its instance (M7.5, `constagg`).
    const_aggs: FxHashMap<u64, (ExprId, u32)>,
    /// Package-level declarations other packages cannot use (`@(private)`, `#+private`).
    not_exported: FxHashSet<SymId>,
    /// The positions of calls to procedures with a `deferred_*` attribute, in checking order
    /// (M7.5: upstream `ViralStateFlag_ContainsDeferredProcedure`, see `no_deferred_call`).
    deferred_calls: Vec<u32>,
    /// The fit score of the last template candidate of a procedure group (see
    /// `poly::group_fit`).
    poly_score: u32,
    /// References recorded by the procedure body or global initializer being checked
    /// (innermost last).
    dep_stack: Vec<Vec<Dep>>,
    /// Named types declared so far (their layouts are checked once all are resolved).
    named_types: Vec<(TypeId, Span)>,
    /// Nesting depth of `defer` statements being checked (no `return` inside).
    defer_depth: u32,
}

impl<'a> Checker<'a> {
    pub(super) fn ex(&self, id: ExprId) -> &'a Expr {
        let f: &'a File = self.file;
        f.expr(id)
    }

    pub(super) fn st(&self, id: StmtId) -> &'a Stmt {
        let f: &'a File = self.file;
        f.stmt(id)
    }

    pub(super) fn ls<T: ListItem>(&self, l: List<T>) -> &'a [T] {
        let f: &'a File = self.file;
        f.list(l)
    }

    pub(super) fn nm(&self, n: &Name) -> &'a str {
        let f: &'a File = self.file;
        f.name(n)
    }

    pub(super) fn sym_str(&self, s: Sym) -> &'a str {
        let f: &'a File = self.file;
        f.str(s)
    }

    pub(super) fn text(&self, e: &Expr) -> String {
        expr_text(self.file, e)
    }
    /// A type's name for diagnostics.
    pub(super) fn tname(&self, t: TypeId) -> String {
        self.out.tt.name(t)
    }
}

fn strip_parens<'f>(f: &'f File, e: &'f Expr) -> &'f Expr {
    match e.kind {
        // `#force_inline f()` is the call itself (inlining is an optimization).
        ExprKind::Paren(inner) | ExprKind::InlineCall { x: inner, .. } => strip_parens(f, f.expr(inner)),
        _ => e,
    }
}

/// Short source-like rendering of an expression for diagnostics.
pub fn expr_text(f: &File, e: &Expr) -> String {
    let t = |x: ExprId| expr_text(f, f.expr(x));
    match e.kind {
        ExprKind::Ident(n) => f.str(n).to_string(),
        ExprKind::Int(i) => f.int(i).to_decimal(),
        ExprKind::Float(text) => f.lit_str(text).to_string(),
        ExprKind::HexFloat(bits) => format!("0h{:016x}", f.hex_bits(bits)),
        ExprKind::Rune(r) => format!("'{}'", char::from_u32(r).unwrap_or('?')),
        ExprKind::Str(s) => format!("{:?}", String::from_utf8_lossy(f.lit(s))),
        ExprKind::Paren(x) => format!("({})", t(x)),
        ExprKind::Unary { op, x } => {
            let o = match op {
                UnaryOp::Pos => "+",
                UnaryOp::Neg => "-",
                UnaryOp::Not => "!",
                UnaryOp::BitNot => "~",
                UnaryOp::CDeref => "*",
                UnaryOp::ExpandValues => "**",
            };
            format!("{o}{}", t(x))
        }
        ExprKind::Binary { op, l, r, .. } => format!("{} {} {}", t(l), op.symbol(), t(r)),
        ExprKind::Ternary { cond, then_, else_ } => format!("{} if {} else {}", t(then_), t(cond), t(else_)),
        ExprKind::Call { callee, args } => {
            // A selector call's implicit first argument is not written (upstream
            // `modified_call`).
            let args: Vec<String> = f.list(args).iter().filter(|&&a| !matches!(f.expr(a).kind, ExprKind::ArrowArg(_))).map(|&a| t(a)).collect();
            format!("{}({})", t(callee), args.join(", "))
        }
        ExprKind::ArrowArg(x) => t(x),
        ExprKind::Cast { ty, x } => format!("cast({}){}", t(ty), t(x)),
        ExprKind::Transmute { ty, x } => format!("transmute({}){}", t(ty), t(x)),
        ExprKind::AddrOf(x) => format!("&{}", t(x)),
        ExprKind::Deref(x) => format!("{}^", t(x)),
        ExprKind::Index { x, i } => format!("{}[{}]", t(x), t(i)),
        ExprKind::Slice { x, lo, hi } => format!("{}[{}:{}]", t(x), lo.map(t).unwrap_or_default(), hi.map(t).unwrap_or_default()),
        ExprKind::Selector { x, name } => format!("{}.{}", t(x), f.name(&name)),
        ExprKind::ImplicitSel(name) => format!(".{}", f.name(&name)),
        ExprKind::Compound { ty, elems } => {
            format!("{}{{{}}}", ty.map(t).unwrap_or_default(), f.list(elems).iter().map(|&a| t(a)).collect::<Vec<_>>().join(", "))
        }
        ExprKind::FieldValue { field, value } => format!("{} = {}", t(field), t(value)),
        ExprKind::TypeAssert { x, ty } => format!("{}.({})", t(x), t(ty)),
        ExprKind::Uninit => "---".to_string(),
        ExprKind::PointerType(x) => format!("^{}", t(x)),
        ExprKind::MultiPointerType(x) => format!("[^]{}", t(x)),
        ExprKind::ArrayType { len, elem } => format!("[{}]{}", len.map(t).unwrap_or_else(|| "?".into()), t(elem)),
        ExprKind::SliceType(x) => format!("[]{}", t(x)),
        ExprKind::DistinctType(x) => format!("distinct {}", t(x)),
        ExprKind::TypeLit(i) => match &f.type_lits[i as usize] {
            TypeLit::Struct { .. } => "struct {...}".to_string(),
            TypeLit::Union { .. } => "union {...}".to_string(),
            TypeLit::Enum { .. } => "enum {...}".to_string(),
            TypeLit::BitSet { .. } => "bit_set[...]".to_string(),
            TypeLit::BitField { .. } => "bit_field {...}".to_string(),
        },
        ExprKind::ProcGroup(_) => "proc{...}".to_string(),
        ExprKind::Context => "context".to_string(),
        ExprKind::Proc(_) => "proc(...)".to_string(),
        ExprKind::PolyType { name, .. } => format!("${}", f.name(&name)),
        ExprKind::TypeidType(_) => "typeid".to_string(),
        ExprKind::MapType { key, value } => format!("map[{}]{}", t(key), t(value)),
        ExprKind::DynArrayType(x) => format!("[dynamic]{}", t(x)),
        ExprKind::FixedDynArrayType { cap, elem } => format!("[dynamic; {}]{}", t(cap), t(elem)),
        ExprKind::MatrixType { rows, cols, elem } => format!("matrix[{}, {}]{}", t(rows), t(cols), t(elem)),
        ExprKind::TypeDirective { name, ty, .. } => format!("#{} {}", f.name(&name), t(ty)),
        ExprKind::Directive { name, args } if f.list(args).is_empty() => format!("#{}", f.name(&name)),
        ExprKind::Directive { name, args } => format!("#{}({})", f.name(&name), f.list(args).iter().map(|&a| t(a)).collect::<Vec<_>>().join(", ")),
        ExprKind::InlineCall { x, .. } => t(x),
        ExprKind::MustTail(x) => format!("#must_tail {}", t(x)),
        ExprKind::Asm => "asm".to_string(),
        ExprKind::AutoCast(x) => format!("auto_cast {}", t(x)),
        ExprKind::OrReturn(x) => format!("{} or_return", t(x)),
        ExprKind::OrElse { x, y } => format!("{} or_else {}", t(x), t(y)),
        ExprKind::OrBranch { x, is_continue, .. } => format!("{} {}", t(x), if is_continue { "or_continue" } else { "or_break" }),
        ExprKind::Spread(x) => format!("..{}", t(x)),
        ExprKind::WhenTernary { cond, then_, else_ } => format!("{} when {} else {}", t(then_), t(cond), t(else_)),
        ExprKind::MaybeUnwrap(x) => format!("{}.?", t(x)),
        ExprKind::Imag(s) => f.lit_str(s).to_string(),
        ExprKind::MatrixIndex { x, row, col } => format!("{}[{}, {}]", t(x), t(row), t(col)),
        ExprKind::RangeKey { lo, hi, inclusive } => format!("{}{}{}", t(lo), if inclusive { "..=" } else { "..<" }, t(hi)),
        ExprKind::GroupWhere { x, cond } => format!("{} where {}", t(x), t(cond)),
        ExprKind::ArrowSel { x, name } => format!("{}->{}", t(x), f.name(&name)),
    }
}

impl<'a> Checker<'a> {
    /// The path of file `fi` of the program.
    pub(super) fn file_path(&self, fi: usize) -> String {
        match &self.prog.source {
            Some(src) => src.locate(self.file.file_starts.get(fi).copied().unwrap_or(0)).0.to_string(),
            None => String::new(),
        }
    }

    /// With the runtime: record the position a bounds check at `off` reports.
    pub(super) fn record_check_loc(&mut self, id: u32, off: u32) {
        if self.prog.runtime.is_none() {
            return;
        }
        let fi = self.file.file_of(off);
        let (l, c) = self.line_col_of(off);
        let path: Rc<str> = self.file_path(fi).into();
        self.out.check_locs.insert(self.out.key(id), (path, l as i32, c as i32));
    }

    /// The offset of the first `[` at or after `off` in the source.
    pub(super) fn open_bracket_after(&self, off: u32) -> u32 {
        let Some(src) = &self.prog.source else { return off };
        let bytes = src.text.as_bytes();
        let mut k = off as usize;
        while k < bytes.len() && bytes[k] != b'[' {
            k += 1;
        }
        k as u32
    }

    /// The 1-based line of `off` within its file.
    pub(super) fn line_of(&self, off: u32) -> u32 {
        self.prog.source.as_ref().map_or(0, |s| s.locate(off).1)
    }

    /// The 1-based (line, column) of `off` within its file.
    pub(super) fn line_col_of(&self, off: u32) -> (u32, u32) {
        self.prog.source.as_ref().map_or((0, 0), |s| {
            let (_, l, c) = s.locate(off);
            (l, c)
        })
    }

    /// The name of the procedure being checked (empty at file scope).
    pub(super) fn cur_proc_name(&self) -> String {
        match self.cur_proc {
            Some(p) => self.out.procs[p].name.clone(),
            None => String::new(),
        }
    }

    /// A type declared by the runtime (M4).
    pub(super) fn runtime_type(&mut self, name: &str, span: Span) -> PResult<TypeId> {
        let s = self.runtime_sym(name, span)?;
        match self.out.syms[s].kind {
            SymKind::TypeName(t) => Ok(t),
            _ => err(at(span), Category::InvalidOp, format!("runtime.{name} is not a type")),
        }
    }

    /// The runtime's `Context` type (M4; requires the runtime).
    pub(super) fn context_type(&mut self, span: Span) -> PResult<TypeId> {
        let s = self.runtime_sym("Context", span)?;
        match self.out.syms[s].kind {
            SymKind::TypeName(t) => {
                self.out.context_ty = Some(t);
                Ok(t)
            }
            _ => err(at(span), Category::InvalidOp, "runtime.Context is not a type"),
        }
    }

    /// A declaration of the runtime package, resolved (M4).
    pub(super) fn runtime_sym(&mut self, name: &str, span: Span) -> PResult<SymId> {
        let Some(rt) = self.prog.runtime else {
            return err(at(span), Category::Unsupported, format!("'{name}' needs base:runtime (compile with --runtime)"));
        };
        // The runtime's `@(private="file")` helpers count too: Vili's generated code calls
        // some (`f16_to_f32`) where upstream's LLVM backend needs no call (M5).
        let s = self.file.names.lookup(name).and_then(|n| {
            self.pkg_scopes[rt].get(&n).copied().or_else(|| {
                (0..self.file_scopes.len())
                    .filter(|&fi| self.file.file_pkg.get(fi).is_some_and(|&p| p as usize == rt))
                    .find_map(|fi| self.file_scopes[fi].get(&n).copied())
            })
        });
        let Some(s) = s else {
            return err(at(span), Category::Undeclared, format!("runtime procedure '{name}' is missing"));
        };
        self.resolve_sym(s)?;
        Ok(s)
    }

    /// A runtime procedure the generated code calls (bounds checks, `__init_context`, ...):
    /// recorded for lowering and reached.
    pub(super) fn runtime_proc(&mut self, name: &'static str, span: Span) -> PResult<usize> {
        if let Some(&p) = self.out.runtime_procs.get(name) {
            return Ok(p);
        }
        let s = self.runtime_sym(name, span)?;
        let SymKind::Proc(p) = self.out.syms[s].kind else {
            return err(at(span), Category::InvalidOp, format!("runtime.{name} is not a procedure"));
        };
        self.reach_proc(p);
        self.out.runtime_procs.insert(name, p);
        Ok(p)
    }

    /// The current procedure needs a `context` value: a non-"odin" procedure creates one
    /// with `runtime.__init_context` (upstream `lb_find_or_generate_context_ptr`).
    pub(super) fn need_context(&mut self) {
        if let Some(p) = self.cur_proc
            && self.out.procs[p].cc != Cc::Odin
            && self.prog.runtime.is_some()
        {
            self.out.procs[p].gen_ctx = true;
            let _ = self.context_type(Span::default());
            let _ = self.runtime_proc("__init_context", Span::default());
        }
    }
}
