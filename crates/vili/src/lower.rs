//! Lowering of the checked AST to OIR.
//!
//! The lowering reads the checker's side tables and never re-derives a semantic fact.
//! Control-flow shapes follow the official compiler's LLVM lowering so that
//! evaluation order and edge cases agree (see comments at each construct):
//! * range loops re-evaluate the upper bound every iteration and, for `..=`, test
//!   `value != upper` before incrementing so `0..=MAX` terminates;
//! * `%%` on signed integers is `r = a % b; if r != 0 && sign(r) != sign(b) { r += b }`;
//! * `&&`, `||` and the ternary forms are short-circuiting;
//! * `switch` tests cases in source order, the default clause is taken last, and
//!   `fallthrough` jumps to the next clause's body;
//! * `return` evaluates its values, stores them (named results, out-pointers, the sret
//!   buffer), then runs the deferred statements, then returns the values evaluated before
//!   the defers (`lb_build_return_stmt`).
//!
//! M3B: values of aggregate types (strings, arrays, slices, structs, unions) live in
//! memory and are handled by address ([`V::M`]); scalars are OIR values ([`V::S`]).
//! Variables of aggregate type, and scalar variables whose address is taken, live in
//! stack slots (globals: in statics); other scalars stay in OIR locals. Signatures come
//! from the checker's ABI lowering (`crate::abi`). OIR values are block-local, so a value
//! is never held across a construct that creates blocks (`has_cf`, `vals_list`, `keep`).

use crate::abi::{self, Part, Pass, Results, RetPass};
use crate::ast::*;
use crate::check::{ArgSrc, ArrowArg, Builtin, CallTarget, Cc, Checked, DeferKind, Selection, Storage, SymKind};
use crate::intern::FxHashMap;
use crate::intern::Sym;
use crate::types::{ConstVal, Core, IntTy, SubStep, TypeId, TypeKind, TypeTable};
use oir::{
    AbiParam, AddrOf, AtomicOrder, BinOp, BlockId, CallConv, CastOp, DataId, ExternId, FloatCC, FuncBuilder, FuncId, GlobalId, InstKind, IntCC, Lanes, Linkage,
    LocalId, Sig, SlotId, StaticId, Term, Ty, UnOp, ValueId, VecCC, VecOp, VecUn,
};

mod arrayops;
mod bitfield;
mod bitsets;
mod call;
mod crypto;
mod equal;
mod guard;
mod intr;
mod maps;
mod numconv;
mod ops;
mod stmt;
mod typeinfo;
mod unions;
mod wide;
use wide::is_wide;
mod orexpr;
mod simd;
mod soa;
mod statics;

/// Name of the C entry point emitted in subset mode.
pub const ENTRY: &str = "main";

#[derive(Clone, Copy)]
enum Callee {
    Func(FuncId),
    Extern(ExternId),
}

/// Where a variable lives.
#[derive(Clone, Copy, Debug)]
enum Var {
    /// A scalar in an OIR local.
    Reg(LocalId),
    /// In a stack slot.
    Slot(SlotId),
    /// At the address held in an OIR local (indirect parameters, `for &v in`, `switch &v in`).
    Ind(LocalId),
    /// A scalar global.
    Global(GlobalId),
    /// A global in a static.
    Static(StaticId),
    /// A foreign variable: the external symbol's memory (M7).
    Extern(ExternId),
    /// The element variable of `for &v in` over an `#soa` array (M7.5, upstream
    /// `EntityFlag_SoaPtrField`): element `idx` of the `#soa` array at `base`, in its
    /// columns.
    Soa { base: LocalId, idx: LocalId, st: TypeId },
}

/// A value: a scalar, or the address of an aggregate.
#[derive(Clone, Copy, Debug)]
enum V {
    S(ValueId),
    M(ValueId),
}

/// An assignable location.
#[derive(Clone, Copy, Debug)]
enum Place {
    Var(Var),
    Mem(ValueId),
    Discard,
    /// `m[k]` on a map (M4): the map's address in a local, the key in a slot, the map type
    /// and the index expression's id. Read by a lookup, written by an insertion.
    Map {
        mp: LocalId,
        key: SlotId,
        mt: TypeId,
        at: u32,
    },
    /// A swizzle `v.zyx` of the array at `base` (M5.5): read as a new array of the selected
    /// elements, written element by element.
    Swizzle {
        base: ValueId,
        elem: TypeId,
        indices: u8,
        count: u8,
    },
    /// A swizzle `x.yx` of an `#soa` element `x` of an array type (M7.5): read by gathering
    /// the element; written by updating the gathered element and scattering it back.
    SoaSwizzle {
        base: LocalId,
        idx: LocalId,
        st: TypeId,
        indices: u8,
        count: u8,
    },
    /// Field `index` of the `bit_field` of type `bt` at `base` (M7, `lower/bitfield.rs`).
    BitField {
        base: ValueId,
        bt: TypeId,
        index: u32,
    },
    /// Element `idx` of the `#soa` array of type `st` at `base` (M7): gathered from its
    /// columns when read, scattered to them when written.
    Soa {
        base: LocalId,
        idx: LocalId,
        st: TypeId,
    },
}

/// A place held across blocks (`Lower::hold_place`): the place, the local its address was
/// saved to, and the block it was computed in.
struct Held {
    p: Place,
    kept: Option<(LocalId, Ty)>,
    block: Option<oir::BlockId>,
}

/// A value kept across blocks: a scalar in a local, an aggregate copied to a slot.
#[derive(Clone, Copy, Debug)]
enum Kept {
    Reg(LocalId, Ty),
    Mem(SlotId),
}

/// A function the lowering generates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Helper {
    /// `vili.str_cmp`.
    StrCmp,
    /// A map key type's hasher and equality procedures (`lower/maps.rs`).
    Hasher(TypeId),
    Equal(TypeId),
}

/// Helper functions the lowering synthesizes on demand (ids after the entry point, in
/// request order), and the constant map data.
#[derive(Default)]
struct Helpers {
    list: Vec<Helper>,
    ids: FxHashMap<Helper, u32>,
    cell_infos: FxHashMap<TypeId, StaticId>,
    map_infos: FxHashMap<(TypeId, TypeId), StaticId>,
    /// Signatures of indirect calls, by procedure type (M4).
    sigs: FxHashMap<TypeId, (oir::SigId, abi::Lowered)>,
    /// C library functions the lowering calls (M4).
    externs: FxHashMap<&'static str, ExternId>,
    /// The external symbol of each foreign variable used (M7).
    foreign_vars: FxHashMap<usize, ExternId>,
    /// The backing array of each `#load_directory(..)` expression (M7), by checker key.
    load_dirs: FxHashMap<u64, (StaticId, u64)>,
    /// The `runtime.Type_Info` record of each type information entry, and the invalid
    /// type's (M4).
    ti_records: FxHashMap<crate::check::typeinfo::TiEntry, StaticId>,
    ti_invalid: Option<StaticId>,
}

/// What a call calls.
enum CallKind {
    Direct(usize),
    /// Through a procedure value (`callee`, kept across the argument evaluation).
    Indirect(Kept, oir::SigId),
}

/// Lower a checked program. A construct the lowering cannot translate, or a broken
/// internal invariant, is a positioned diagnostic, never a crash (`lower/guard.rs`).
pub fn lower(file: &File, ck: &mut Checked) -> Result<oir::Module, crate::source::Diag> {
    let mut tt = std::mem::take(&mut ck.tt);
    let m = guard::guarded(|| lower_with(file, ck, &mut tt));
    ck.tt = tt;
    m
}

fn lower_with(file: &File, ck: &Checked, tt: &mut TypeTable) -> oir::Module {
    let mut m = oir::Module { name: "main".into(), ..Default::default() };
    // Item ids are assigned in checker order (declaration order), so they are stable.
    let mut callees = Vec::with_capacity(ck.procs.len());
    // The procedures this program defines, by link name: a foreign declaration of one of
    // them (`foreign _ { @(link_name = "X") f :: proc "odin" () --- }` with an
    // `@(export, link_name = "X")` definition, upstream `tests/issues/test_issue_7798`; M5)
    // calls the definition, as the linker would resolve it.
    let mut defined: FxHashMap<&str, (u32, usize)> = FxHashMap::default();
    {
        let mut n = 0u32;
        for (i, p) in ck.procs.iter().enumerate() {
            if (p.foreign && is_runtime_synth(&p.link_name)) || (!p.foreign && p.body_checked) {
                if !p.foreign {
                    defined.entry(p.link_name.as_str()).or_insert((n, i));
                }
                n += 1;
            }
        }
    }
    let mut nfuncs = 0u32;
    for p in &ck.procs {
        if p.foreign && is_runtime_synth(&p.link_name) {
            // Declared by the runtime, defined by the compiler (upstream
            // `lb_create_startup_runtime`/`lb_create_cleanup_runtime`).
            callees.push(Callee::Func(FuncId(nfuncs)));
            nfuncs += 1;
        } else if !p.foreign && !p.body_checked {
            // A library procedure the program never reaches: not emitted.
            callees.push(Callee::Extern(ExternId(u32::MAX)));
        } else if p.foreign
            && let Some(&(f, di)) = defined.get(p.link_name.as_str())
        {
            let same = p.abi.as_ref().map(|a| &a.sig) == ck.procs[di].abi.as_ref().map(|a| &a.sig) && p.c_vararg == ck.procs[di].c_vararg;
            if !same {
                guard::fail(
                    p.span.lo,
                    format!(
                        "foreign procedure '{}' is declared with a different machine signature than its definition; Vili does not support this yet",
                        p.link_name
                    ),
                );
            }
            callees.push(Callee::Func(FuncId(f)));
        } else if p.foreign {
            // Several foreign declarations of one symbol (`write` in `core:sys/posix` and
            // `core:os`, M5) share one extern, as upstream's declarations share one LLVM
            // function.
            let sig = p.abi.as_ref().expect("lowered signature").sig.clone();
            match m.externs.iter().position(|e| e.name == p.link_name) {
                Some(i) if m.externs[i].sig == sig && m.externs[i].variadic == p.c_vararg => callees.push(Callee::Extern(ExternId(i as u32))),
                Some(_) => {
                    guard::fail(
                        p.span.lo,
                        format!("foreign procedure '{}' is declared with different machine signatures; Vili does not support this yet", p.link_name),
                    );
                    // Keeps `callees` indexed by procedure (M7: an index panic followed).
                    callees.push(Callee::Extern(ExternId(u32::MAX)));
                }
                None => {
                    m.externs.push(oir::Extern { name: p.link_name.clone(), sig, variadic: p.c_vararg });
                    callees.push(Callee::Extern(ExternId(m.externs.len() as u32 - 1)));
                }
            }
        } else {
            callees.push(Callee::Func(FuncId(nfuncs)));
            nfuncs += 1;
        }
    }
    let mut strings: FxHashMap<Vec<u8>, DataId> = FxHashMap::default();
    // Globals: scalars whose address is never taken stay OIR globals; the rest are statics.
    let global_syms: FxHashMap<usize, usize> = ck
        .syms
        .iter()
        .enumerate()
        .filter_map(|(sid, s)| match s.kind {
            SymKind::Var { storage: Storage::Global(g), .. } => Some((g, sid)),
            _ => None,
        })
        .collect();
    let mut globals = Vec::with_capacity(ck.globals.len());
    for (gi, g) in ck.globals.iter().enumerate() {
        let taken = global_syms.get(&gi).is_some_and(|s| ck.addr_taken.contains(s));
        // A cstring global initialised with a constant needs a relocation: a static.
        let reloc = matches!(g.init, Some(ConstVal::Str(_))) || g.init_expr.is_some();
        if !abi::is_aggregate_in(tt, g.ty) && !taken && !reloc && !g.thread_local {
            let ty = abi::scalar_ty(tt, g.ty);
            let init = match &g.init {
                Some(v) => const_bits_of(g.ty, ty, v),
                None => 0,
            };
            m.globals.push(oir::Global { name: g.link_name.clone(), ty, init });
            globals.push(Var::Global(GlobalId(m.globals.len() as u32 - 1)));
        } else {
            let l = tt.layout(g.ty).expect("checked layout");
            let mut st = oir::Static {
                name: g.link_name.clone(),
                size: l.size.max(1) as u32,
                align: l.align.max(1) as u32,
                init: Vec::new(),
                relocs: Vec::new(),
                thread_local: g.thread_local,
            };
            match &g.init {
                // A string constant of a `u8`, `u16` or `rune` array type (M7): its elements.
                Some(ConstVal::Str(s))
                    if let Some(TypeKind::Array { elem, .. }) = tt.base(g.ty).map(|b| tt.kind(b).clone())
                        && let Some((_, bytes)) = string_array_elems(s, elem.core()) =>
                {
                    st.init = vec![0; st.size as usize];
                    st.init[..bytes.len()].copy_from_slice(&bytes);
                }
                // An empty `string` has a null data pointer (upstream).
                Some(ConstVal::Str(s)) if g.ty.core() == Core::String => {
                    st.init = vec![0; 16];
                    st.init[8..16].copy_from_slice(&(s.len() as u64).to_le_bytes());
                    if !s.is_empty() {
                        let id = intern_str(&mut m, &mut strings, s);
                        st.relocs.push((0, AddrOf::Data(id, 0)));
                    }
                }
                // `string16`/`cstring16` (M5): UTF-16 data.
                Some(ConstVal::Str(s)) if matches!(g.ty.core(), Core::String16 | Core::Cstring16) => {
                    let id = intern_str16(&mut m, &mut strings, s);
                    st.init = vec![0; if g.ty.core() == Core::String16 { 16 } else { 8 }];
                    if g.ty.core() == Core::String16 {
                        st.init[8..16].copy_from_slice(&(utf16_units(s).len() as u64).to_le_bytes());
                    }
                    if !(s.is_empty() && g.ty.core() == Core::String16) {
                        st.relocs.push((0, AddrOf::Data(id, 0)));
                    }
                }
                // A slice from `#load` (M7): {data, count}, null data when empty.
                Some(ConstVal::Str(s)) if let Some((align, es)) = byte_slice_layout(&mut *tt, g.ty) => {
                    st.init = vec![0; 16];
                    st.init[8..16].copy_from_slice(&(s.len() as u64 / es).to_le_bytes());
                    if !s.is_empty() {
                        let id = intern_blob(&mut m, &mut strings, s, align);
                        st.relocs.push((0, AddrOf::Data(id, 0)));
                    }
                }
                Some(ConstVal::Str(s)) => {
                    let id = intern_str(&mut m, &mut strings, s);
                    st.init = vec![0; 8];
                    st.relocs.push((0, AddrOf::Data(id, 0)));
                }
                // A bit_set of more than 64 bits or 128-bit integer (M7.5: the first was
                // refused with `const_bits`'s 64-bit assertion): all its bytes.
                Some(ConstVal::Int(i)) if !g.ty.is_endian() && (tt.is_wide_bit_set(g.ty) || is_wide(g.ty)) => {
                    st.init = i.le_bytes(st.size as usize);
                }
                Some(v) => {
                    let ty = abi::scalar_ty(tt, g.ty);
                    st.init = const_bits_of(g.ty, ty, v).to_le_bytes()[..ty.bytes() as usize].to_vec();
                    // An enum or bit_set of a big-endian type is swapped in memory (M7).
                    if tt.swapped_in_memory(g.ty) {
                        st.init.reverse();
                    }
                }
                None => {}
            }
            if let Some((e, inst)) = g.init_expr {
                st.init = vec![0; st.size as usize];
                let saved = ck.inst.replace(inst);
                let mut si = statics::StaticInit { f: file, ck, tt: &mut *tt, m: &mut m, strings: &mut strings, callees: &callees };
                si.fill(file.expr(e), g.ty, 0, &mut st);
                ck.inst.set(saved);
            }
            m.statics.push(st);
            globals.push(Var::Static(StaticId(m.statics.len() as u32 - 1)));
        }
    }
    let mut helpers = Helpers::default();
    typeinfo::alloc_records(ck, tt, &mut m, &mut helpers, &globals);
    // One set of builder buffers for every procedure (M6.5).
    let mut store = oir::BuilderStore::default();
    // A `Lower` for one function: builder `b`, lowered signature, and the procedure whose
    // instance context it uses; every other field starts the same (M7.5, MR-11: the
    // initializer was written out five times).
    macro_rules! lower_fn {
        ($b:expr, $lowered:expr, $pid:expr) => {
            Lower {
                f: file,
                ck,
                tt: &mut *tt,
                m: &mut m,
                callees: &callees,
                strings: &mut strings,
                helpers: &mut helpers,
                globals: &globals,
                nfuncs,
                b: $b,
                vars: FxHashMap::default(),
                over_aligned: FxHashMap::default(),
                targets: Vec::new(),
                defers: Vec::new(),
                arrow_cache: FxHashMap::default(),
                soa_cols: FxHashMap::default(),
                ctx: None,
                ctx_stack: Vec::new(),
                ctx_owned: None,
                pid: $pid,
                lowered: $lowered,
                no_bc: false,
                held_free: Vec::new(),
            }
        };
    }
    for (pid, p) in ck.procs.iter().enumerate() {
        if p.foreign && is_runtime_synth(&p.link_name) {
            // Declared by the runtime, defined by the compiler (upstream
            // `lb_create_startup_runtime`/`lb_create_cleanup_runtime`): global
            // initialization in `Checked::global_init_order`, then the `@(init)` procedures;
            // the cleanup calls the `@(fini)` procedures.
            ck.inst.set(0);
            let lowered = p.abi.clone().expect("lowered signature");
            let b = FuncBuilder::new(p.link_name.clone(), lowered.sig.clone(), Linkage::Local);
            let mut l = lower_fn!(b, lowered, pid);
            l.prologue();
            if p.link_name == "__$startup_runtime" {
                l.global_inits();
                l.call_all(&ck.init_procs);
            } else {
                l.call_all(&ck.fini_procs);
            }
            l.b.terminate(Term::Ret(None));
            let f = l.b.finish();
            m.funcs.push(f);
            continue;
        }
        if p.foreign || !p.body_checked {
            continue;
        }
        // A polymorphic template is never lowered, only its instances (M7.5: INVARIANTS §9
        // item 6; until then this relied on the checker never marking a template checked).
        assert!(!p.poly, "lowering the polymorphic template {}", p.link_name);
        let lit = ck.proc_lit(file, pid).expect("procedure literal");
        ck.inst.set(p.inst);
        let linkage = if p.export { Linkage::Export } else { Linkage::Local };
        let lowered = p.abi.clone().expect("lowered signature");
        let b = FuncBuilder::new_with(p.link_name.clone(), lowered.sig.clone(), linkage, std::mem::take(&mut store));
        let mut l = lower_fn!(b, lowered, pid);
        l.no_bc = ck.no_bounds_check || lit.tags.iter().any(|t| file.name(t) == "no_bounds_check");
        l.prologue();
        l.scoped(lit.body.as_ref().unwrap().stmts);
        if l.b.is_open() {
            // Falling off the end: a procedure without results, or with named results
            // (returns their values); the checker rejects a missing return otherwise.
            if p.results.is_empty() {
                l.b.terminate(Term::Ret(None));
            } else if !p.result_syms.is_empty() {
                l.finish_return(Vec::new());
            } else {
                l.b.terminate(Term::Unreachable);
            }
        }
        let (f, st) = l.b.finish_with();
        store = st;
        debug_assert_eq!(
            m.funcs.len(),
            match callees[pid] {
                Callee::Func(f) => f.index(),
                _ => unreachable!(),
            }
        );
        m.funcs.push(f);
    }
    if ck.rtti.is_some() {
        let lowered = abi::lower_sig_ctx(tt, &[], &[], abi::Mode::C, false);
        let b = FuncBuilder::new("vili.type_info".into(), lowered.sig.clone(), Linkage::Local);
        let mut l = lower_fn!(b, lowered, ck.main_proc);
        l.fill_records();
    }
    // Subset-mode entry point: C `main` initializes the globals, runs the `@(init)`
    // procedures, calls the Odin `main` with a null context, then the `@(fini)`
    // procedures, as the runtime's startup would. With the runtime, its own C `main`
    // starts the program (`intrinsics.__entry_point`); the entry slot then holds an unused
    // local stub, keeping the helpers' numbering.
    let entry = if ck.uses_entry_point {
        let mut b = FuncBuilder::new("vili.no_entry".into(), Sig::simple(vec![], None, CallConv::C), Linkage::Local);
        b.terminate(Term::Ret(None));
        b
    } else {
        ck.inst.set(0);
        let i32t = TypeId::int(IntTy::I32);
        let lowered = abi::lower_sig_ctx(tt, &[], &[i32t], abi::Mode::C, false);
        let b = FuncBuilder::new(ENTRY.into(), Sig::simple(vec![], Some(AbiParam::new(Ty::I32)), CallConv::C), Linkage::Export);
        let mut l = lower_fn!(b, lowered, ck.main_proc);
        l.global_inits();
        l.call_all(&ck.init_procs);
        l.call_all(&[ck.main_proc]);
        l.call_all(&ck.fini_procs);
        let zero = l.iconst(Ty::I32, 0);
        l.b.terminate(Term::Ret(Some(zero)));
        l.b
    };
    m.funcs.push(entry.finish());
    // Generated helpers; one may request more (appended).
    let mut k = 0;
    while k < helpers.list.len() {
        let h = helpers.list[k];
        debug_assert_eq!(m.funcs.len(), (nfuncs + 1) as usize + k);
        let f = match h {
            Helper::StrCmp => str_cmp_helper(),
            Helper::Hasher(_) | Helper::Equal(_) => {
                ck.inst.set(0);
                let (params, result, name) = match h {
                    Helper::Hasher(_) => (vec![TypeId::RAWPTR, TypeId::int(IntTy::Uintptr)], TypeId::int(IntTy::Uintptr), "hasher"),
                    _ => (vec![TypeId::RAWPTR, TypeId::RAWPTR], TypeId::BOOL, "equal"),
                };
                let lowered = abi::lower_sig_ctx(tt, &params, &[result], abi::Mode::Odin, false);
                let b = FuncBuilder::new(format!("vili.{name}.{k}"), lowered.sig.clone(), Linkage::Local);
                let mut l = lower_fn!(b, lowered, ck.main_proc);
                l.key_helper(h);
                l.b.finish()
            }
        };
        m.funcs.push(f);
        k += 1;
    }
    m
}

pub(crate) use crate::types::{string_array_elems, utf16_units};

/// Runtime procedures the compiler defines (declared `foreign` by `base:runtime`).
fn is_runtime_synth(link_name: &str) -> bool {
    matches!(link_name, "__$startup_runtime" | "__$cleanup_runtime")
}

/// A `string16`/`cstring16` constant's data: its UTF-16 code units, little-endian, with a
/// terminating 0 unit (M5).
fn intern_str16(m: &mut oir::Module, strings: &mut FxHashMap<Vec<u8>, DataId>, s: &[u8]) -> DataId {
    let mut bytes: Vec<u8> = utf16_units(s).iter().flat_map(|u| u.to_le_bytes()).collect();
    bytes.push(0); // `intern_str` adds the second byte of the terminator.
    intern_str(m, strings, &bytes)
}

/// For a slice type `t`, the data alignment and element size of a constant of it made from
/// bytes (`#load(path, []T)`; upstream `lb_find_or_add_entity_string_byte_slice_with_type`):
/// `[]u8` data is byte-aligned, other data is aligned to `max(align_of(T), 16)`.
fn byte_slice_layout(tt: &mut TypeTable, t: TypeId) -> Option<(u32, u64)> {
    let Some(TypeKind::Slice(elem)) = tt.base(t).map(|b| tt.kind(b).clone()) else { return None };
    if elem == TypeId::int(IntTy::U8) {
        return Some((1, 1));
    }
    let l = tt.layout(elem).expect("checked layout");
    Some((l.align.max(16) as u32, l.size.max(1)))
}

/// Interned constant data `s` aligned to `align` (M7, `#load` slices; a NUL byte follows).
fn intern_blob(m: &mut oir::Module, strings: &mut FxHashMap<Vec<u8>, DataId>, s: &[u8], align: u32) -> DataId {
    if align <= 1 {
        return intern_str(m, strings, s);
    }
    // The key ends in a non-zero byte, so it never equals a string's key (which ends in 0).
    let mut key = s.to_vec();
    key.push(0);
    key.push(align.trailing_zeros() as u8 + 1);
    let next = strings.len();
    let id = *strings.entry(key).or_insert_with(|| DataId(next as u32));
    if id.index() == m.data.len() {
        let mut bytes = s.to_vec();
        bytes.push(0);
        m.data.push(oir::Data { name: format!("main.$str{}", id.0), bytes, align });
    }
    id
}

fn intern_str(m: &mut oir::Module, strings: &mut FxHashMap<Vec<u8>, DataId>, s: &[u8]) -> DataId {
    let mut bytes = s.to_vec();
    bytes.push(0);
    let next = strings.len();
    let id = *strings.entry(bytes.clone()).or_insert_with(|| DataId(next as u32));
    if id.index() == m.data.len() {
        m.data.push(oir::Data { name: format!("main.$str{}", id.0), bytes, align: 1 });
    }
    id
}

/// `vili.str_cmp(a, alen, b, blen) -> i64`: lexicographic unsigned byte comparison (-1, 0,
/// 1), as the official runtime's `string_cmp`.
fn str_cmp_helper() -> oir::Func {
    let p = AbiParam::new;
    let sig = Sig::simple(vec![p(Ty::Ptr), p(Ty::I64), p(Ty::Ptr), p(Ty::I64)], Some(p(Ty::I64)), CallConv::C);
    let mut b = FuncBuilder::new("vili.str_cmp".into(), sig, Linkage::Local);
    let i = b.new_local(Ty::I64);
    let n = b.new_local(Ty::I64);
    let get = |b: &mut FuncBuilder, l: u32, t| b.ins(InstKind::LocalGet(LocalId(l)), t);
    let zero = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
    b.ins_void(InstKind::LocalSet(i, zero));
    let (al, bl) = (get(&mut b, 1, Ty::I64), get(&mut b, 3, Ty::I64));
    let lt = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: al, b: bl }, Ty::I8);
    let (tb, eb, head) = (b.new_block(), b.new_block(), b.new_block());
    b.terminate(Term::Br { cond: lt, then_: tb, else_: eb });
    b.switch_to(tb);
    let al = get(&mut b, 1, Ty::I64);
    b.ins_void(InstKind::LocalSet(n, al));
    b.terminate(Term::Jump(head));
    b.switch_to(eb);
    let bl = get(&mut b, 3, Ty::I64);
    b.ins_void(InstKind::LocalSet(n, bl));
    b.terminate(Term::Jump(head));
    let (body, tail, differ, next) = (b.new_block(), b.new_block(), b.new_block(), b.new_block());
    b.switch_to(head);
    let (iv, nv) = (b.ins(InstKind::LocalGet(i), Ty::I64), b.ins(InstKind::LocalGet(n), Ty::I64));
    let more = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: iv, b: nv }, Ty::I8);
    b.terminate(Term::Br { cond: more, then_: body, else_: tail });
    let bytes = |b: &mut FuncBuilder| {
        let iv = b.ins(InstKind::LocalGet(i), Ty::I64);
        let (ap, bp) = (b.ins(InstKind::LocalGet(LocalId(0)), Ty::Ptr), b.ins(InstKind::LocalGet(LocalId(2)), Ty::Ptr));
        let pa = b.ins(InstKind::PtrAdd { ptr: ap, idx: Some(iv), scale: 1, off: 0 }, Ty::Ptr);
        let pb = b.ins(InstKind::PtrAdd { ptr: bp, idx: Some(iv), scale: 1, off: 0 }, Ty::Ptr);
        (b.ins(InstKind::Load { ty: Ty::I8, ptr: pa, off: 0 }, Ty::I8), b.ins(InstKind::Load { ty: Ty::I8, ptr: pb, off: 0 }, Ty::I8))
    };
    b.switch_to(body);
    let (ca, cb) = bytes(&mut b);
    let ne = b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I8, a: ca, b: cb }, Ty::I8);
    b.terminate(Term::Br { cond: ne, then_: differ, else_: next });
    b.switch_to(next);
    let iv = b.ins(InstKind::LocalGet(i), Ty::I64);
    let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
    let i1 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: iv, b: one }, Ty::I64);
    b.ins_void(InstKind::LocalSet(i, i1));
    b.terminate(Term::Jump(head));
    // The bytes differ: -1 if a's byte is smaller (unsigned), else 1.
    b.switch_to(differ);
    let (ca, cb) = bytes(&mut b);
    let lt = b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: Ty::I8, a: ca, b: cb }, Ty::I8);
    let w = b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: lt }, Ty::I64);
    let two = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 2 }, Ty::I64);
    let m = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: w, b: two }, Ty::I64);
    let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: one, b: m }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    // Common prefix: compare the lengths.
    b.switch_to(tail);
    let (al, bl) = (get(&mut b, 1, Ty::I64), get(&mut b, 3, Ty::I64));
    let lt = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: al, b: bl }, Ty::I8);
    let gt = b.ins(InstKind::Icmp { cc: IntCC::Sgt, ty: Ty::I64, a: al, b: bl }, Ty::I8);
    let lt64 = b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: lt }, Ty::I64);
    let gt64 = b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: gt }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: gt64, b: lt64 }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    b.finish()
}

fn mask(ty: Ty, v: u64) -> u64 {
    if ty.bits() >= 64 { v } else { v & ((1u64 << ty.bits()) - 1) }
}

/// The bits of constant `v` of type `t` held in a `ty` value: an endian-specific type's
/// native bits in its byte order (M5).
fn const_bits_of(t: TypeId, ty: Ty, v: &ConstVal) -> u64 {
    if !t.is_endian() {
        return const_bits(ty, v);
    }
    let native = t.native();
    let nty = if native.core() == Core::F16 { Ty::I16 } else { native.oir() };
    let bits = const_bits(nty, v);
    let big = matches!(t.core(), Core::EndianInt(_, crate::types::Endian::Big) | Core::EndianFloat(_, crate::types::Endian::Big));
    if !big {
        return bits;
    }
    let n = ty.bytes() as usize;
    let mut b = bits.to_le_bytes();
    b[..n].reverse();
    u64::from_le_bytes(b)
}

fn const_bits(ty: Ty, v: &ConstVal) -> u64 {
    match v {
        ConstVal::Int(i) => mask(ty, i.to_i128().expect("typed integer constant fits in 64 bits") as u64),
        ConstVal::Bool(b) => *b as u64,
        // Narrowed bit-exactly (NaN payloads kept, as upstream's constants).
        ConstVal::Float(f) => match ty {
            Ty::F32 => crate::floatbits::f64_to_f32(f.to_f64()).to_bits() as u64,
            // An `f16` constant (M5): its binary16 bits.
            Ty::I16 => crate::floatbits::f64_to_f16(f.to_f64()) as u64,
            _ => f.to_f64().to_bits(),
        },
        ConstVal::Str(_) => panic!("string constant has no bit pattern"),
        ConstVal::Typeid(_) => panic!("typeid constants are lowered by `constant`"),
    }
}

/// What runs when a scope closes, with the context current where it was registered: a
/// deferred statement sees that context, not the one current at the exit (M7, upstream
/// `lb_build_defer_stmt` restores `context_stack.count` to the defer's).
#[derive(Clone, Debug)]
enum Deferred {
    /// A `defer` statement.
    Stmt(StmtId, Option<LocalId>),
    /// A `deferred_*` procedure (M5) with the values it receives, kept in temporaries.
    Call(usize, Vec<(SlotId, TypeId)>, Option<LocalId>),
}

struct Target {
    label: Option<Sym>,
    brk: BlockId,
    cont: Option<BlockId>,
    /// False for labeled `if`/blocks, which only `break label` can target.
    unlabeled: bool,
    /// Number of defer scopes open outside the target (those stay when jumping to it).
    defer_depth: usize,
}

struct Lower<'a> {
    /// The address of `x` of a selector call `x->f(..)` being lowered (keyed by `x`'s
    /// expression): `x` is evaluated once, for the callee, and read again for the implicit
    /// first argument (M7, upstream `selector_values`).
    arrow_cache: FxHashMap<u32, LocalId>,
    /// The column table of each `#soa` type used in this function (`soa_columns`; M7.5,
    /// MR-23: rebuilt on every element access before).
    soa_cols: FxHashMap<TypeId, std::rc::Rc<[(u32, u32)]>>,
    f: &'a File,
    ck: &'a Checked,
    tt: &'a mut TypeTable,
    m: &'a mut oir::Module,
    callees: &'a [Callee],
    strings: &'a mut FxHashMap<Vec<u8>, DataId>,
    helpers: &'a mut Helpers,
    globals: &'a [Var],
    nfuncs: u32,
    b: FuncBuilder,
    /// Stack slots of types aligned above 16 (M7, `#align(64)`): over-allocated at 16 and
    /// addressed rounded up to their alignment (OIR slots are aligned to at most 16).
    over_aligned: FxHashMap<SlotId, u32>,
    vars: FxHashMap<usize, Var>,
    targets: Vec<Target>,
    /// Deferred statements of each open scope (innermost last).
    defers: Vec<Vec<Deferred>>,
    ctx: Option<LocalId>,
    /// Contexts replaced by `context` writes: (previous pointer local, previous owner
    /// depth, depth of the scope that made the copy) (M4).
    ctx_stack: Vec<(Option<LocalId>, Option<usize>, usize)>,
    /// The scope depth whose fresh copy the current context is, if any.
    ctx_owned: Option<usize>,
    pid: usize,
    lowered: abi::Lowered,
    /// Inside `#no_bounds_check` (M6.5): index and slice checks are not emitted. Set by the
    /// procedure's tag and by the statement directive, which `#bounds_check` undoes
    /// (upstream `lb_bounds_check_disabled`: lexical, a nested procedure starts afresh).
    no_bc: bool,
    /// Locals free for holding a place's address across blocks, by machine type (M7.5,
    /// `hold_place`): reused, so a function needs only as many as it holds at once.
    held_free: Vec<(Ty, LocalId)>,
}

fn strip<'f>(f: &'f File, e: &'f Expr) -> &'f Expr {
    match e.kind {
        ExprKind::Paren(x) | ExprKind::InlineCall { x, .. } => strip(f, f.expr(x)),
        _ => e,
    }
}

impl<'a> Lower<'a> {
    fn ex(&self, id: ExprId) -> &'a Expr {
        let f: &'a File = self.f;
        f.expr(id)
    }
    fn st(&self, id: StmtId) -> &'a Stmt {
        let f: &'a File = self.f;
        f.stmt(id)
    }
    fn ls<T: ListItem>(&self, l: List<T>) -> &'a [T] {
        let f: &'a File = self.f;
        f.list(l)
    }
    fn exprs(&self, l: ExprList) -> Vec<&'a Expr> {
        self.ls(l).iter().map(|&e| self.ex(e)).collect()
    }
    fn strip(&self, e: &'a Expr) -> &'a Expr {
        let f: &'a File = self.f;
        let e = strip(f, e);
        // `x when c else y`: the branch the checker chose (M4).
        if let ExprKind::WhenTernary { cond, then_, else_ } = e.kind {
            let t = matches!(self.ck.const_of(cond), Some(ConstVal::Bool(true)));
            return self.strip(self.ex(if t { then_ } else { else_ }));
        }
        e
    }

    fn ty(&self, e: &Expr) -> TypeId {
        self.ck.ty(e.id)
    }

    // ------------------------------------------------------------- types

    fn agg(&self, t: TypeId) -> bool {
        abi::is_aggregate_in(self.tt, t)
    }
    /// The OIR type of a scalar type.
    fn sty(&mut self, t: TypeId) -> Ty {
        abi::scalar_ty(self.tt, t)
    }
    fn size(&mut self, t: TypeId) -> u32 {
        self.tt.size_of(t).expect("checked layout") as u32
    }
    /// The offset of `len` in `[dynamic; cap]elem` (M7).
    fn fixed_len_at(&mut self, cap: u64, elem: TypeId) -> u64 {
        self.tt.fixed_dyn_len_offset(cap, elem).expect("checked layout")
    }
    fn align(&mut self, t: TypeId) -> u32 {
        self.tt.align_of(t).expect("checked layout").max(1) as u32
    }
    fn base_kind(&self, t: TypeId) -> Option<TypeKind> {
        if t.is_predeclared() {
            return None;
        }
        let b = self.tt.base(t)?;
        match self.tt.kind(b) {
            TypeKind::Predeclared => None,
            k => Some(k.clone()),
        }
    }
    /// The type used for arithmetic, comparison and conversion of a scalar: an enum's
    /// base integer, a bit_set's unsigned integer of its size, otherwise the type itself.
    fn mt(&mut self, t: TypeId) -> TypeId {
        match t.core() {
            Core::Enum => self.tt.enum_base(t).expect("an enum"),
            Core::BitSet if self.tt.is_wide_bit_set(t) => TypeId::int(IntTy::U128),
            Core::BitSet => match self.sty(t) {
                Ty::I8 => TypeId::int(IntTy::U8),
                Ty::I16 => TypeId::int(IntTy::U16),
                Ty::I32 => TypeId::int(IntTy::U32),
                _ => TypeId::int(IntTy::U64),
            },
            _ if t.is_untyped() && t != TypeId::UNTYPED_NIL && t != TypeId::UNTYPED_STRING => t.default_type(),
            _ => t,
        }
    }

    // ------------------------------------------------------------- small helpers

    /// Code after a terminator (e.g. statements following `return`) goes into a fresh,
    /// unreachable block.
    fn ensure_open(&mut self) {
        if !self.b.is_open() {
            let blk = self.b.new_block();
            self.b.switch_to(blk);
        }
    }

    fn jump(&mut self, to: BlockId) {
        if self.b.is_open() {
            self.b.terminate(Term::Jump(to));
        }
    }

    fn iconst(&mut self, ty: Ty, v: u64) -> ValueId {
        self.b.ins(InstKind::Iconst { ty, imm: mask(ty, v) }, ty)
    }

    fn zero(&mut self, ty: Ty) -> ValueId {
        if ty == Ty::V128 {
            let z = self.iconst(Ty::I8, 0);
            return self.b.ins(InstKind::VSplat { lanes: Lanes::I8x16, a: z }, Ty::V128);
        }
        if ty.is_float() { self.b.ins(InstKind::Fconst { ty, value: 0.0 }, ty) } else { self.iconst(ty, 0) }
    }

    /// A fresh stack slot of `size` bytes, padded to a multiple of 8 so the ABI's
    /// register-sized parts can be read and written whole.
    fn raw_temp(&mut self, size: u32, align: u32) -> SlotId {
        if align > 16 {
            let s = self.b.new_slot((size.max(1) + align - 16).next_multiple_of(8), 16);
            self.over_aligned.insert(s, align);
            return s;
        }
        self.b.new_slot(size.max(1).next_multiple_of(8), align.max(1))
    }
    fn temp(&mut self, t: TypeId) -> SlotId {
        let (size, align) = (self.size(t), self.align(t));
        self.raw_temp(size, align)
    }
    fn slot_addr(&mut self, s: SlotId) -> ValueId {
        let p = self.b.ins(InstKind::SlotAddr(s), Ty::Ptr);
        let Some(&align) = self.over_aligned.get(&s) else { return p };
        // `(p + align - 1) & -align`.
        let i = self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: p }, Ty::I64);
        let k = self.iconst(Ty::I64, u64::from(align - 1));
        let i = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: k }, Ty::I64);
        let m = self.iconst(Ty::I64, !u64::from(align - 1));
        let i = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: i, b: m }, Ty::I64);
        self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: i }, Ty::Ptr)
    }
    fn ptr_add(&mut self, p: ValueId, off: u32) -> ValueId {
        if off == 0 {
            return p;
        }
        self.b.ins(InstKind::PtrAdd { ptr: p, idx: None, scale: 1, off: off as i32 }, Ty::Ptr)
    }
    fn load(&mut self, ty: Ty, p: ValueId, off: u32) -> ValueId {
        self.b.ins(InstKind::Load { ty, ptr: p, off: off as i32 }, ty)
    }
    fn store_at(&mut self, ty: Ty, p: ValueId, off: u32, val: ValueId) {
        self.b.ins_void(InstKind::Store { ty, ptr: p, off: off as i32, val });
    }
    fn copy(&mut self, dst: ValueId, src: ValueId, size: u32) {
        if size > 0 {
            self.b.ins_void(InstKind::MemCopy { dst, src, size });
        }
    }
    fn memzero(&mut self, dst: ValueId, size: u32) {
        if size > 0 {
            self.b.ins_void(InstKind::MemZero { dst, size });
        }
    }
    fn local_get(&mut self, l: LocalId, ty: Ty) -> ValueId {
        self.b.ins(InstKind::LocalGet(l), ty)
    }
    fn local_of(&mut self, v: ValueId) -> LocalId {
        let ty = self.b.func.value_types[v.index()];
        let l = self.b.new_local(ty);
        self.b.ins_void(InstKind::LocalSet(l, v));
        l
    }
    /// An integer of any width as an `I64` (sign- or zero-extended by its type).
    /// A boolean of machine type `from` as one of machine type `to`: widened, or compared
    /// with zero and then widened.
    pub(super) fn bool_width(&mut self, v: ValueId, from: Ty, to: Ty) -> ValueId {
        if from == to {
            return v;
        }
        let c = if from == Ty::I8 {
            v
        } else {
            let z = self.zero(from);
            self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: from, a: v, b: z }, Ty::I8)
        };
        if to == Ty::I8 { c } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to, a: c }, to) }
    }

    fn widen_i64(&mut self, t: TypeId, v: ValueId) -> ValueId {
        let t = self.mt(t);
        // An endian-specific index or length (M5.5: `core:time/timezone`'s `u32be` counts).
        if t.is_endian() {
            return Self::scalar(self.ext_convert(t, TypeId::int(IntTy::Int), V::S(v)));
        }
        self.convert(t, TypeId::int(IntTy::Int), v)
    }

    /// The zero value of `t`.
    fn zero_value(&mut self, t: TypeId) -> V {
        if self.agg(t) {
            let s = self.temp(t);
            let p = self.slot_addr(s);
            let size = self.size(t);
            self.memzero(p, size);
            V::M(p)
        } else {
            let ty = self.sty(t);
            V::S(self.zero(ty))
        }
    }

    /// The memory of an aggregate value, or a scalar stored to a fresh temporary.
    fn mem_of(&mut self, v: V, t: TypeId) -> ValueId {
        match v {
            V::M(p) => p,
            V::S(x) => {
                let s = self.temp(t);
                let p = self.slot_addr(s);
                let ty = self.sty(t);
                let x = self.swap_memory_order(t, ty, x);
                self.store_at(ty, p, 0, x);
                p
            }
        }
    }

    fn scalar(v: V) -> ValueId {
        match v {
            V::S(x) => x,
            V::M(_) => unreachable!("aggregate used as a scalar"),
        }
    }

    /// Keep values across blocks.
    fn keep(&mut self, vs: &[(V, TypeId)]) -> Vec<Kept> {
        vs.iter()
            .map(|&(v, t)| match v {
                V::S(x) => {
                    let ty = self.b.func.value_types[x.index()];
                    Kept::Reg(self.local_of(x), ty)
                }
                V::M(p) => {
                    let s = self.temp(t);
                    let d = self.slot_addr(s);
                    self.store_mem(d, t, V::M(p));
                    Kept::Mem(s)
                }
            })
            .collect()
    }

    /// Hold a place while a value that may create blocks is evaluated (M7.5: assignments
    /// take the target's address first, as upstream). An address the place holds is saved
    /// to a local; `unhold_place` reads it back only if the current block changed, so in
    /// the common case the local is never read and `oir::opt` removes the save.
    fn hold_place(&mut self, p: Place) -> Held {
        let block = self.b.current_block();
        let kept = match p {
            Place::Mem(v) | Place::Swizzle { base: v, .. } | Place::BitField { base: v, .. } if block.is_some() => {
                let ty = self.b.func.value_types[v.index()];
                let l = match self.held_free.iter().rposition(|&(t, _)| t == ty) {
                    Some(i) => self.held_free.swap_remove(i).1,
                    None => self.b.new_local(ty),
                };
                self.b.ins_void(InstKind::LocalSet(l, v));
                Some((l, ty))
            }
            _ => None,
        };
        Held { p, kept, block }
    }

    fn unhold_place(&mut self, h: Held) -> Place {
        let Held { mut p, kept, block } = h;
        if let Some((l, ty)) = kept {
            let now = self.b.current_block();
            if now.is_some() && now != block {
                let v = self.local_get(l, ty);
                match &mut p {
                    Place::Mem(x) | Place::Swizzle { base: x, .. } | Place::BitField { base: x, .. } => *x = v,
                    _ => unreachable!("only address places are held"),
                }
            }
            self.held_free.push((ty, l));
        }
        p
    }

    fn restore(&mut self, k: Kept) -> V {
        match k {
            Kept::Reg(l, ty) => V::S(self.local_get(l, ty)),
            Kept::Mem(s) => V::M(self.slot_addr(s)),
        }
    }

    // ------------------------------------------------------------- constants

    /// The data pointer of a `string` constant: null when empty, as upstream emits
    /// (`lb_const_value`; M7: ols `delete`s such strings, which frees a null pointer).
    fn str_data(&mut self, s: &[u8]) -> ValueId {
        if s.is_empty() {
            return self.iconst(Ty::Ptr, 0);
        }
        self.cstr_data(s)
    }

    /// The data pointer of a `cstring` constant (never null).
    fn cstr_data(&mut self, s: &[u8]) -> ValueId {
        let id = intern_str(self.m, self.strings, s);
        self.b.ins(InstKind::DataAddr(id), Ty::Ptr)
    }

    /// The static `[N]runtime.Load_Directory_File` of a `#load_directory` (one per
    /// expression): each `{name: string, data: []u8}`, empty data with a null pointer.
    fn load_dir_static(&mut self, key: u64) -> (StaticId, u64) {
        if let Some(&r) = self.helpers.load_dirs.get(&key) {
            return r;
        }
        let (fty, files) = self.ck.load_dirs[&key].clone();
        let offs = self.tt.field_offsets(fty).expect("checked layout");
        let esize = self.tt.layout(fty).expect("checked layout").size;
        let mut init = vec![0u8; (esize * files.len() as u64).max(1) as usize];
        let mut relocs = Vec::new();
        for (i, (name, data)) in files.iter().enumerate() {
            let base = i as u64 * esize;
            for (fi, bytes) in [(0usize, name.as_bytes()), (1, &data[..])] {
                let at = (base + offs[fi]) as usize;
                if !bytes.is_empty() {
                    let id = intern_str(self.m, self.strings, bytes);
                    relocs.push((at as u32, AddrOf::Data(id, 0)));
                }
                init[at + 8..at + 16].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
            }
        }
        let align = self.tt.layout(fty).expect("checked layout").align.max(1) as u32;
        let id = StaticId(self.m.statics.len() as u32);
        let name = format!("vili.load_directory.{}", self.m.statics.len());
        self.m.statics.push(oir::Static { name, size: init.len() as u32, align, init, relocs, thread_local: false });
        let r = (id, files.len() as u64);
        self.helpers.load_dirs.insert(key, r);
        r
    }

    /// A unary operator on a scalar value `v` of type `t` (not 128-bit, complex or `f16`).
    pub(super) fn unary_scalar(&mut self, op: UnaryOp, t: TypeId, v: ValueId) -> ValueId {
        let mt = self.mt(t);
        let ty = self.sty(t);
        match op {
            UnaryOp::Pos => v,
            UnaryOp::Neg if mt.is_float() => self.b.ins(InstKind::Un { op: UnOp::FNeg, ty, a: v }, ty),
            UnaryOp::ExpandValues => unreachable!("lowered above"),
            UnaryOp::CDeref => unreachable!("rejected by the checker"),
            UnaryOp::Neg => self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: v }, ty),
            // `b8`..`b64` too (M5.5): compared in 8 bits, then given the type's width.
            // By truthiness: a payload other than 0 or 1 (a transmute) is true, so its
            // negation is `false` (M5.5: tests/issues/test_issue_bool_comparison_truthiness).
            // `~b` on a boolean is a bitwise not of its whole width (M7: upstream
            // `LLVMBuildNot` on the `i8`/`iN` value, so `~true` is 254, still true).
            UnaryOp::BitNot if mt.is_boolean() => self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: v }, ty),
            UnaryOp::Not if mt.is_boolean() => {
                let z = self.iconst(ty, 0);
                let n = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: v, b: z }, Ty::I8);
                self.bool_width(n, Ty::I8, ty)
            }
            UnaryOp::BitNot if t.core() == Core::BitSet => {
                // The members the set lacks (upstream `mask &~ x`; M7.5: bits no member
                // names are cleared, as for a constant).
                let bits = 8 * self.size(t) as u64;
                let mask = self.tt.bit_set_mask(t, bits).to_bits128().expect("a bit_set of at most 64 bits") as u64;
                let m = self.iconst(ty, mask);
                let nv = self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: v }, ty);
                self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: nv, b: m }, ty)
            }
            UnaryOp::BitNot => self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: v }, ty),
            UnaryOp::Not => unreachable!("checked"),
        }
    }

    /// A `string` value {data, len} in a fresh temporary.
    fn make_string(&mut self, data: ValueId, len: ValueId) -> V {
        let s = self.temp(TypeId::STRING);
        let p = self.slot_addr(s);
        self.store_at(Ty::Ptr, p, 0, data);
        self.store_at(Ty::I64, p, 8, len);
        V::M(p)
    }

    fn constant(&mut self, t: TypeId, v: &ConstVal) -> V {
        let t = if t.is_untyped() && t != TypeId::UNTYPED_STRING { t.default_type() } else { t };
        // A string constant of a `u8`, `u16` or `rune` array type (M7): its elements.
        if let ConstVal::Str(s) = v
            && let Some(TypeKind::Array { elem, .. }) = self.base_kind(t)
            && let Some((_, bytes)) = string_array_elems(s, elem.core())
        {
            let r = self.temp(t);
            let p = self.slot_addr(r);
            if !bytes.is_empty() {
                let al = self.align(elem);
                let id = intern_blob(self.m, self.strings, &bytes, al);
                let src = self.b.ins(InstKind::DataAddr(id), Ty::Ptr);
                self.copy(p, src, bytes.len() as u32);
            }
            return V::M(p);
        }
        // A scalar constant of an array or `#simd` type (M5, `x: simd.u8x16 : u8(0xff)`):
        // the element value in every element.
        if let Some(TypeKind::Array { len, elem } | TypeKind::Simd { len, elem }) = self.base_kind(t)
            && !matches!(v, ConstVal::Str(_))
        {
            let ev = self.constant(elem, v);
            return self.broadcast(ev, elem, t, len as u32, elem);
        }
        // An endian-specific constant (M5): the native value in the type's byte order.
        if t.is_endian() {
            let n = self.constant(t.native(), v);
            return self.native_to_endian(t, n);
        }
        match v {
            ConstVal::Int(i) if self.tt.is_wide_bit_set(t) => self.wbs_const(t, i),
            ConstVal::Int(i) if is_wide(t) => self.wide_const(i),
            ConstVal::Typeid(x) => {
                let id = self.tt.typeid_of(*x);
                V::S(self.iconst(Ty::I64, id))
            }
            ConstVal::Float(f) if is_wide(t) => self.wide_const(&f.as_integer().expect("integral constant")),
            ConstVal::Str(s) if t.core() == Core::String16 => {
                let data = if s.is_empty() {
                    self.iconst(Ty::Ptr, 0)
                } else {
                    let id = intern_str16(self.m, self.strings, s);
                    self.b.ins(InstKind::DataAddr(id), Ty::Ptr)
                };
                let len = self.iconst(Ty::I64, utf16_units(s).len() as u64);
                self.make_string(data, len)
            }
            ConstVal::Str(s) if t.core() == Core::Cstring16 => {
                let id = intern_str16(self.m, self.strings, s);
                V::S(self.b.ins(InstKind::DataAddr(id), Ty::Ptr))
            }
            ConstVal::Str(s) if t.core() == Core::String || t == TypeId::UNTYPED_STRING => {
                let data = self.str_data(s);
                let len = self.iconst(Ty::I64, s.len() as u64);
                self.make_string(data, len)
            }
            ConstVal::Str(s) if let Some((align, es)) = byte_slice_layout(&mut *self.tt, t) => {
                let data = if s.is_empty() {
                    self.iconst(Ty::Ptr, 0)
                } else {
                    let id = intern_blob(self.m, self.strings, s, align);
                    self.b.ins(InstKind::DataAddr(id), Ty::Ptr)
                };
                let r = self.temp(t);
                let p = self.slot_addr(r);
                self.store_at(Ty::Ptr, p, 0, data);
                let n = self.iconst(Ty::I64, s.len() as u64 / es);
                self.store_at(Ty::I64, p, 8, n);
                V::M(p)
            }
            ConstVal::Str(s) => V::S(self.cstr_data(s)),
            // `f16` (M5): its binary16 bits in an `I16` value.
            ConstVal::Float(f) if t.core() == Core::F16 => V::S(self.iconst(Ty::I16, crate::floatbits::f64_to_f16(f.to_f64()) as u64)),
            ConstVal::Int(i) if t.core() == Core::F16 => V::S(self.iconst(Ty::I16, crate::floatbits::f64_to_f16(i.to_f64()) as u64)),
            ConstVal::Float(f) => {
                let ty = self.sty(t);
                if ty == Ty::F32 && f.to_f64().is_nan() {
                    // An `f32` NaN keeps its exact payload and signalling state, as the
                    // official compiler's constants do (M5): `Fconst` carries an f64 that the
                    // backends narrow in hardware, which would quiet it. Its bits instead.
                    let bits = crate::floatbits::f64_to_f32(f.to_f64()).to_bits();
                    let i = self.iconst(Ty::I32, bits as u64);
                    return V::S(self.bits_as(Ty::I32, Ty::F32, i));
                }
                if ty.is_float() {
                    V::S(self.b.ins(InstKind::Fconst { ty, value: f.to_f64() }, ty))
                } else {
                    // A float constant converted to an integer type (checked integral).
                    let i = f.as_integer().and_then(|i| i.to_i128()).expect("integral constant");
                    V::S(self.iconst(ty, i as u64))
                }
            }
            ConstVal::Int(i) if t.is_float() => {
                let ty = self.sty(t);
                V::S(self.b.ins(InstKind::Fconst { ty, value: i.to_f64() }, ty))
            }
            _ => {
                let ty = self.sty(t);
                let bits = const_bits(ty, v);
                V::S(self.iconst(ty, bits))
            }
        }
    }

    // ------------------------------------------------------------- variables

    fn new_var(&mut self, sid: usize, t: TypeId) -> Var {
        let v = if self.agg(t) || self.ck.addr_taken.contains(&sid) {
            Var::Slot(self.temp(t))
        } else {
            let ty = self.sty(t);
            Var::Reg(self.b.new_local(ty))
        };
        self.vars.insert(sid, v);
        v
    }

    /// The symbol a declared name introduces (None for `_` and names without one).
    fn decl_sym(&self, name: &Name) -> Option<(usize, TypeId)> {
        if self.f.name(name) == "_" {
            return None;
        }
        let sid = *self.ck.decl_syms.get(&self.ck.key(name.span.lo))?;
        match &self.ck.syms[sid].kind {
            SymKind::Var { ty, storage: Storage::Local, .. } => Some((sid, *ty)),
            _ => None,
        }
    }

    /// Declare the variable a name introduces.
    fn sym_var(&mut self, name: &Name) -> Option<(Var, TypeId)> {
        let (sid, ty) = self.decl_sym(name)?;
        Some((self.new_var(sid, ty), ty))
    }

    fn var_of(&mut self, sid: usize) -> Var {
        match &self.ck.syms[sid].kind {
            SymKind::Var { storage: Storage::Global(g), .. } => self.globals[*g],
            // Declared on first use, so an unused one needs no symbol (M7).
            &SymKind::Var { storage: Storage::Foreign(i), .. } => {
                if let Some(&x) = self.helpers.foreign_vars.get(&i) {
                    return Var::Extern(x);
                }
                // Several declarations of one symbol (two packages) share it.
                let name = &self.ck.foreign_vars[i];
                let x = match self.m.externs.iter().position(|x| &x.name == name) {
                    Some(k) => ExternId(k as u32),
                    None => {
                        self.m.externs.push(oir::Extern { name: name.clone(), sig: Sig::simple(Vec::new(), None, CallConv::C), variadic: false });
                        ExternId(self.m.externs.len() as u32 - 1)
                    }
                };
                self.helpers.foreign_vars.insert(i, x);
                Var::Extern(x)
            }
            _ => *self.vars.get(&sid).expect("variable declared before use"),
        }
    }

    /// The address of place `p`, if it has one: a variable or memory. Maps, swizzles,
    /// `#soa` elements and bit_field fields are read and written by value. (M7.5, MR-10: this
    /// match was repeated at six sites, each extended for every new kind of place.)
    fn place_addr(&mut self, p: Place) -> Option<ValueId> {
        match p {
            Place::Var(var) => Some(self.var_addr(var)),
            Place::Mem(p) => Some(p),
            Place::Discard | Place::Map { .. } | Place::Swizzle { .. } | Place::Soa { .. } | Place::SoaSwizzle { .. } | Place::BitField { .. } => None,
        }
    }

    /// The address of `x`, which the checker found addressable.
    pub(crate) fn addr_of_place(&mut self, x: &'a Expr) -> ValueId {
        let p = self.place(x);
        self.place_addr(p).expect("checked: addressable")
    }

    fn var_addr(&mut self, v: Var) -> ValueId {
        match v {
            Var::Slot(s) => self.slot_addr(s),
            Var::Ind(l) => self.local_get(l, Ty::Ptr),
            Var::Static(s) => self.b.ins(InstKind::StaticAddr(s), Ty::Ptr),
            Var::Extern(x) => self.b.ins(InstKind::ExternAddr(x), Ty::Ptr),
            Var::Reg(_) | Var::Global(_) => unreachable!("scalar register variable has no address"),
            Var::Soa { .. } => unreachable!("an #soa element variable has no address"),
        }
    }

    fn load_place(&mut self, p: Place, t: TypeId) -> V {
        match p {
            Place::Var(Var::Reg(l)) => {
                let ty = self.sty(t);
                V::S(self.local_get(l, ty))
            }
            Place::Var(Var::Global(g)) => {
                let ty = self.sty(t);
                V::S(self.b.ins(InstKind::GlobalGet(g), ty))
            }
            Place::Var(Var::Soa { base, idx, st }) => self.soa_load(st, base, idx),
            Place::Var(v) => {
                let a = self.var_addr(v);
                self.load_mem(a, t)
            }
            Place::Mem(a) => self.load_mem(a, t),
            Place::Map { mp, key, mt, .. } => self.map_load(mp, key, mt),
            Place::Swizzle { base, elem, indices, count } => {
                let esz = self.tt.size_of(elem).expect("checked layout") as u32;
                let s = self.temp(t);
                for k in 0..u32::from(count) {
                    let i = u32::from(indices >> (2 * k) & 3);
                    let src = self.ptr_add(base, i * esz);
                    let v = self.load_mem(src, elem);
                    let dst = self.slot_addr(s);
                    let dst = self.ptr_add(dst, k * esz);
                    self.store_mem(dst, elem, v);
                }
                V::M(self.slot_addr(s))
            }
            Place::Soa { base, idx, st } => self.soa_load(st, base, idx),
            Place::SoaSwizzle { base, idx, st, indices, count } => {
                let el = self.soa_load(st, base, idx);
                let V::M(p) = el else { unreachable!("an array element is in memory") };
                let (soa, _) = self.soa_info(st).expect("an #soa array");
                let Some(TypeKind::Array { elem, .. }) = self.base_kind(soa.elem) else { unreachable!("an array element") };
                self.load_place(Place::Swizzle { base: p, elem, indices, count }, t)
            }
            Place::BitField { base, bt, index } => self.bit_field_load(base, bt, index),
            Place::Discard => unreachable!("load from `_`"),
        }
    }

    /// Store array value `v` through swizzle `base.(indices)`: every element is read before
    /// any is written, so `v.xy = v.yx` swaps (upstream evaluates the value first).
    fn store_swizzle(&mut self, base: ValueId, elem: TypeId, indices: u8, count: u8, t: TypeId, v: V) {
        let esz = self.tt.size_of(elem).expect("checked layout") as u32;
        let src = match v {
            V::M(a) => a,
            v => {
                let s = self.temp(t);
                let a = self.slot_addr(s);
                self.store_mem(a, t, v);
                a
            }
        };
        // A copy of the value first: it may alias the target.
        let s = self.temp(t);
        let copy = self.slot_addr(s);
        let size = self.size(t);
        self.copy(copy, src, size);
        for k in 0..u32::from(count) {
            let i = u32::from(indices >> (2 * k) & 3);
            let from = self.ptr_add(copy, k * esz);
            let x = self.load_mem(from, elem);
            let to = self.ptr_add(base, i * esz);
            self.store_mem(to, elem, x);
        }
    }

    fn load_mem(&mut self, a: ValueId, t: TypeId) -> V {
        if self.agg(t) {
            V::M(a)
        } else {
            let ty = self.sty(t);
            let x = self.load(ty, a, 0);
            V::S(self.swap_memory_order(t, ty, x))
        }
    }

    /// Whether `t` is an enum or bit_set with a big-endian base (M7): native in registers, swapped in
    /// memory.
    pub(super) fn swapped_in_memory(&self, t: TypeId) -> bool {
        self.tt.swapped_in_memory(t)
    }

    /// A scalar of type `t` swapped between register and memory order (its own inverse).
    fn swap_memory_order(&mut self, t: TypeId, ty: Ty, x: ValueId) -> ValueId {
        if self.swapped_in_memory(t) { self.b.ins(InstKind::Un { op: UnOp::Bswap, ty, a: x }, ty) } else { x }
    }

    fn store_place(&mut self, p: Place, t: TypeId, v: V) {
        match p {
            Place::Discard => {}
            Place::Var(Var::Reg(l)) => self.b.ins_void(InstKind::LocalSet(l, Self::scalar(v))),
            Place::Var(Var::Global(g)) => self.b.ins_void(InstKind::GlobalSet(g, Self::scalar(v))),
            Place::Var(Var::Soa { base, idx, st }) => self.soa_store(st, base, idx, v),
            Place::Var(var) => {
                let a = self.var_addr(var);
                self.store_mem(a, t, v);
            }
            Place::Mem(a) => self.store_mem(a, t, v),
            Place::Map { mp, key, mt, at } => self.map_store(mp, key, mt, at, v),
            Place::Swizzle { base, elem, indices, count } => self.store_swizzle(base, elem, indices, count, t, v),
            Place::BitField { base, bt, index } => self.bit_field_store(base, bt, index, v),
            Place::Soa { base, idx, st } => self.soa_store(st, base, idx, v),
            Place::SoaSwizzle { base, idx, st, indices, count } => {
                let (soa, _) = self.soa_info(st).expect("an #soa array");
                let Some(TypeKind::Array { elem, .. }) = self.base_kind(soa.elem) else { unreachable!("an array element") };
                // The value first (it may read the element), then the element.
                let vt = self.temp(t);
                let vp = self.slot_addr(vt);
                self.store_mem(vp, t, v);
                let el = self.soa_load(st, base, idx);
                let V::M(p) = el else { unreachable!("an array element is in memory") };
                let pl = self.local_of(p);
                let vp = self.slot_addr(vt);
                let p = self.local_get(pl, Ty::Ptr);
                self.store_swizzle(p, elem, indices, count, t, V::M(vp));
                let p = self.local_get(pl, Ty::Ptr);
                self.soa_store(st, base, idx, V::M(p));
            }
        }
    }

    /// Zero-initialize a variable. An aggregate (or any variable in memory) is zeroed in
    /// place: building the zero value in a temporary and copying it would double the
    /// frame (M3B fix).
    fn zero_var(&mut self, var: Var, t: TypeId) {
        match var {
            Var::Reg(_) | Var::Global(_) => {
                let z = self.zero_value(t);
                self.store_place(Place::Var(var), t, z);
            }
            _ if self.agg(t) => {
                let a = self.var_addr(var);
                let size = self.size(t);
                self.memzero(a, size);
            }
            _ => {
                let z = self.zero_value(t);
                self.store_place(Place::Var(var), t, z);
            }
        }
    }

    fn store_mem(&mut self, a: ValueId, t: TypeId, v: V) {
        match v {
            V::M(src) => {
                let size = self.size(t);
                // A 16-byte `#simd` value as one vector load and store (M7.5): its producers
                // store it whole, and two 8-byte stores read back as one 16-byte load stall
                // store forwarding.
                if size == 16 && t.core() == Core::Simd {
                    let v = self.load(Ty::V128, src, 0);
                    self.store_at(Ty::V128, a, 0, v);
                    return;
                }
                self.copy(a, src, size);
            }
            V::S(x) => {
                let ty = self.sty(t);
                let x = self.swap_memory_order(t, ty, x);
                self.store_at(ty, a, 0, x);
            }
        }
    }

    // ------------------------------------------------------------- prologue / ABI

    fn prologue(&mut self) {
        let p = &self.ck.procs[self.pid];
        let (params, syms, results, rsyms) = (p.params.clone(), p.param_syms.clone(), p.results.clone(), p.result_syms.clone());
        self.ctx = self.lowered.ctx.map(LocalId);
        if self.ctx.is_none() && p.gen_ctx {
            // A non-"odin" procedure that needs a context makes one (upstream
            // `lb_find_or_generate_context_ptr`: `__init_context` in the entry block).
            let ct = self.ck.context_ty.expect("context type");
            let s = self.temp(ct);
            let a = self.slot_addr(s);
            let init = *self.ck.runtime_procs.get("__init_context").expect("runtime __init_context");
            let Callee::Func(f) = self.callees[init] else { unreachable!("__init_context has a body") };
            self.b.call_func(f, &[a], None);
            self.ctx = Some(self.local_of(a));
        }
        for (k, (&t, &sid)) in params.iter().zip(&syms).enumerate() {
            let (pass, first) = self.lowered.params[k].clone();
            let var = match pass {
                Pass::Scalar(_) if !self.ck.addr_taken.contains(&sid) => Var::Reg(LocalId(first)),
                Pass::Scalar(a) => {
                    let s = self.temp(t);
                    let ptr = self.slot_addr(s);
                    let v = self.local_get(LocalId(first), a.ty);
                    self.store_at(a.ty, ptr, 0, v);
                    Var::Slot(s)
                }
                Pass::Parts(parts) => {
                    let s = self.temp_parts(t, &parts);
                    let ptr = self.slot_addr(s);
                    for (i, part) in parts.iter().enumerate() {
                        let v = self.local_get(LocalId(first + i as u32), part.ty);
                        self.store_at(part.ty, ptr, part.off, v);
                    }
                    Var::Slot(s)
                }
                Pass::Indirect => Var::Ind(LocalId(first)),
                Pass::Ignore => Var::Slot(self.temp(t)),
            };
            self.vars.insert(sid, var);
        }
        // Named results: zero, or their (checked constant) default value (M5).
        let defaults = self.ck.proc_lit(self.f, self.pid).map(|l| l.result_defaults.clone()).unwrap_or_default();
        for (k, (&t, &sid)) in results.iter().zip(&rsyms).enumerate() {
            let v = self.new_var(sid, t);
            let init = match defaults.get(k).copied().flatten() {
                Some(d) => self.val_as(self.ex(d), t),
                None => self.zero_value(t),
            };
            self.store_place(Place::Var(v), t, init);
        }
    }

    /// A temporary able to hold `t` and every ABI part at its offset.
    fn temp_parts(&mut self, t: TypeId, parts: &[Part]) -> SlotId {
        let size = self.size(t);
        let need = parts.iter().map(|p| p.off + p.ty.bytes()).max().unwrap_or(0).max(size);
        let align = self.align(t).max(parts.iter().map(|p| p.ty.bytes()).max().unwrap_or(1));
        self.raw_temp(need, align)
    }

    /// Read the ABI parts of the value at `ptr` (via a padded copy when a part would read
    /// past the value).
    fn load_parts(&mut self, ptr: ValueId, t: TypeId, parts: &[Part]) -> Vec<ValueId> {
        let size = self.size(t);
        let src = if parts.iter().any(|p| p.off + p.ty.bytes() > size) {
            // The bytes past the value are defined as zero (never read uninitialized).
            let s = self.temp_parts(t, parts);
            let d = self.slot_addr(s);
            let need = parts.iter().map(|p| p.off + p.ty.bytes()).max().unwrap_or(0);
            self.memzero(d, need);
            self.copy(d, ptr, size);
            d
        } else {
            ptr
        };
        parts.iter().map(|p| self.load(p.ty, src, p.off)).collect()
    }

    /// The machine values of one result `v` of type `t` passed as `rp`.
    fn ret_values(&mut self, v: V, t: TypeId, rp: &RetPass) -> Vec<ValueId> {
        match rp {
            RetPass::Void => Vec::new(),
            RetPass::Scalar(_) => vec![Self::scalar(v)],
            RetPass::Parts(parts) => {
                let p = self.mem_of(v, t);
                self.load_parts(p, t, parts)
            }
            RetPass::Sret => {
                let dst = self.local_get(LocalId(0), Ty::Ptr);
                let src = self.mem_of(v, t);
                let size = self.size(t);
                self.copy(dst, src, size);
                Vec::new()
            }
        }
    }

    fn emit_ret(&mut self, vals: Vec<ValueId>) {
        match vals.len() {
            0 => self.b.terminate(Term::Ret(None)),
            1 => self.b.terminate(Term::Ret(Some(vals[0]))),
            _ => self.b.ret_n(&vals),
        }
    }

    /// Store the result values where the convention wants them; returns the register
    /// values to return (computed before the defers run).
    fn result_values(&mut self, vs: &[V]) -> Vec<ValueId> {
        let results = self.ck.procs[self.pid].results.clone();
        match self.lowered.results.clone() {
            Results::Single(rp) => match vs.first() {
                Some(&v) => self.ret_values(v, results[0], &rp),
                None => Vec::new(),
            },
            Results::Tuple { tuple, offsets, ret } => {
                // Zeroed first: the padding between results is read with the registers.
                let s = self.temp(tuple);
                let p = self.slot_addr(s);
                let size = self.size(tuple);
                self.memzero(p, size);
                for ((&v, &t), &off) in vs.iter().zip(&results).zip(&offsets) {
                    let dst = self.ptr_add(p, off);
                    self.store_mem(dst, t, v);
                }
                self.ret_values(V::M(p), tuple, &ret)
            }
            Results::Split { out, last } => {
                let n = results.len();
                for i in 0..n - 1 {
                    let dst = self.local_get(LocalId(out[i]), Ty::Ptr);
                    self.store_mem(dst, results[i], vs[i]);
                }
                self.ret_values(vs[n - 1], results[n - 1], &last)
            }
        }
    }

    /// `return vs` (empty: a bare return of the named results).
    fn finish_return(&mut self, vals: Vec<V>) {
        let p = &self.ck.procs[self.pid];
        let (results, rsyms) = (p.results.clone(), p.result_syms.clone());
        let vals: Vec<V> = if vals.is_empty() && !results.is_empty() {
            rsyms
                .iter()
                .zip(&results)
                .map(|(&s, &t)| {
                    let v = self.var_of(s);
                    self.load_place(Place::Var(v), t)
                })
                .collect()
        } else {
            vals
        };
        let has_defers = self.defers.iter().any(|d| !d.is_empty());
        if !has_defers {
            let regs = self.result_values(&vals);
            self.emit_ret(regs);
            return;
        }
        // Snapshot the values, store them into the named results and the result
        // locations, run the defers, then return the snapshot.
        let pairs: Vec<(V, TypeId)> = vals.iter().copied().zip(results.iter().copied()).collect();
        let kept = self.keep(&pairs);
        if !rsyms.is_empty() {
            for (i, (&s, &t)) in rsyms.iter().zip(&results).enumerate() {
                let v = self.restore(kept[i]);
                let pl = Place::Var(self.var_of(s));
                self.store_place(pl, t, v);
            }
        }
        let vals: Vec<V> = kept.iter().map(|&k| self.restore(k)).collect();
        let regs = self.result_values(&vals);
        let regs_l: Vec<LocalId> = regs.iter().map(|&r| self.local_of(r)).collect();
        self.run_defers(0);
        self.ensure_open();
        let regs: Vec<ValueId> = regs_l
            .iter()
            .map(|&l| {
                let ty = self.b.func.locals[l.index()];
                self.local_get(l, ty)
            })
            .collect();
        self.emit_ret(regs);
    }

    // ------------------------------------------------------------- places

    fn place(&mut self, e: &'a Expr) -> Place {
        let e = self.strip(e);
        if !self.arrow_cache.is_empty()
            && let Some(&l) = self.arrow_cache.get(&e.id.0)
        {
            return Place::Mem(self.local_get(l, Ty::Ptr));
        }
        match e.kind {
            // A package member `pkg.name` is resolved like an identifier.
            ExprKind::Ident(_) | ExprKind::Selector { .. } if !matches!(e.kind, ExprKind::Selector { .. }) || self.ck.ident(e.id).is_some() => {
                let Some(sid) = self.ck.ident(e.id) else { return Place::Discard };
                match &self.ck.syms[sid].kind {
                    SymKind::Var { .. } => match self.var_of(sid) {
                        Var::Soa { base, idx, st } => Place::Soa { base, idx, st },
                        v => Place::Var(v),
                    },
                    _ => Place::Discard,
                }
            }
            ExprKind::Context => {
                let p = self.ctx_ptr();
                Place::Mem(p)
            }
            // `p^` of an `#soa` pointer (M7.5): the element it indexes.
            ExprKind::Deref(x) if self.ty(self.ex(x)).core() == Core::SoaPointer => {
                let (base, idx, st) = self.soa_ptr_parts(self.ex(x));
                Place::Soa { base, idx, st }
            }
            ExprKind::Deref(x) => Place::Mem(self.expr(self.ex(x))),
            ExprKind::Selector { x, .. } | ExprKind::ArrowSel { x, .. } => {
                if let ExprKind::ArrowSel { .. } = e.kind {
                    self.arrow_receiver(x);
                }
                let x = self.ex(x);
                let sel = *self.ck.selections.get(&self.ck.key(e.id.0)).expect("checked selector");
                let deref = match sel {
                    Selection::Field { deref, .. }
                    | Selection::Builtin { deref, .. }
                    | Selection::UsingPtr { deref, .. }
                    | Selection::Swizzle { deref, .. }
                    | Selection::SoaColumn { deref, .. }
                    | Selection::BitField { deref, .. } => deref,
                };
                // A field of an `#soa` element (M7): within its column. M7.5: also through an
                // `#soa` pointer (`p.x`).
                let via_soa_ptr = self.ck.soa_ptr_sels.contains(&self.ck.key(e.id.0));
                if !deref && (via_soa_ptr || self.is_soa_elem(x)) {
                    let (base, idx, st, elem) = if via_soa_ptr {
                        let (base, idx, st) = self.soa_ptr_parts(x);
                        let elem = self.soa_info(st).expect("an #soa array").0.elem;
                        (base, idx, st, elem)
                    } else {
                        let Place::Soa { base, idx, st } = self.place(x) else { unreachable!("an #soa element") };
                        (base, idx, st, self.ty(x))
                    };
                    let off = match sel {
                        Selection::Field { index, .. } => self.tt.field_offsets(elem).expect("checked layout")[index as usize] as u32,
                        Selection::Builtin { off, .. } => off,
                        Selection::Swizzle { indices, count: 1, .. } => {
                            let Some(TypeKind::Array { elem: ae, .. }) = self.base_kind(elem) else { unreachable!("checked swizzle") };
                            u32::from(indices & 3) * self.size(ae)
                        }
                        Selection::UsingPtr { ptr_off, off, .. } => {
                            let a = self.soa_field_place(st, base, idx, ptr_off);
                            let p = self.load(Ty::Ptr, a, 0);
                            return Place::Mem(self.ptr_add(p, off));
                        }
                        Selection::BitField { index, off, bt, .. } => {
                            let a = self.soa_field_place(st, base, idx, off);
                            return Place::BitField { base: a, bt, index };
                        }
                        Selection::Swizzle { indices, count, .. } => return Place::SoaSwizzle { base, idx, st, indices, count },
                        Selection::SoaColumn { .. } => unreachable!("checked: an #soa element"),
                    };
                    return Place::Mem(self.soa_field_place(st, base, idx, off));
                }
                let (base, st) = if deref {
                    let pt = self.ty(x);
                    let Some(TypeKind::Pointer(inner)) = self.base_kind(pt) else { unreachable!() };
                    (self.expr(x), inner)
                } else {
                    let xt = self.ty(x);
                    let v = self.val(x);
                    (self.mem_of(v, xt), xt)
                };
                let off = match sel {
                    Selection::SoaColumn { index, .. } => {
                        let t = self.ty(e);
                        return self.soa_column_slice(st, base, index as usize, t);
                    }
                    Selection::Field { index, .. } => self.tt.field_offsets(st).expect("checked layout")[index as usize] as u32,
                    Selection::Builtin { off, .. } => off,
                    Selection::UsingPtr { ptr_off, off, .. } => {
                        let p = self.load(Ty::Ptr, base, ptr_off);
                        return Place::Mem(self.ptr_add(p, off));
                    }
                    Selection::Swizzle { indices, count, .. } => {
                        let Some(TypeKind::Array { elem, .. }) = self.base_kind(st) else { unreachable!("checked swizzle") };
                        return Place::Swizzle { base, elem, indices, count };
                    }
                    Selection::BitField { index, off, bt, .. } => {
                        let a = self.ptr_add(base, off);
                        return Place::BitField { base: a, bt, index };
                    }
                };
                Place::Mem(self.ptr_add(base, off))
            }
            ExprKind::Index { x, i } => {
                let (x, i) = (self.ex(x), self.ex(i));
                if self.is_map_index(e) {
                    return self.map_place(e, x, i);
                }
                if self.is_soa_index(e) {
                    return self.soa_index_place(x, i);
                }
                if let Some(p) = self.soa_lane_place(x, i) {
                    return p;
                }
                Place::Mem(self.index_addr(x, i))
            }
            _ => {
                // Not addressable: a temporary holding the value.
                let t = self.ty(e);
                let v = self.val(e);
                Place::Mem(self.mem_of(v, t))
            }
        }
    }

    /// Base address, length (None for multi-pointers) and element type of an indexable
    /// operand.
    fn seq(&mut self, x: &'a Expr) -> (ValueId, Option<ValueId>, TypeId) {
        let xt = self.ty(x);
        if xt.core() == Core::String {
            let v = self.val(x);
            let p = self.mem_of(v, xt);
            return (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), TypeId::int(IntTy::U8));
        }
        // `string16` (M5): `u16` code units.
        if xt.core() == Core::String16 {
            let v = self.val(x);
            let p = self.mem_of(v, xt);
            return (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), TypeId::int(IntTy::U16));
        }
        if matches!(self.base_kind(xt), Some(TypeKind::Pointer(inner)) if inner.core() == Core::String16) {
            let p = self.expr(x);
            return (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), TypeId::int(IntTy::U16));
        }
        // Through a pointer to a string (M5, upstream `type_deref`).
        if matches!(self.base_kind(xt), Some(TypeKind::Pointer(inner)) if inner.core() == Core::String) {
            let p = self.expr(x);
            return (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), TypeId::int(IntTy::U8));
        }
        let (kind, via_ptr) = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner))
                if matches!(inner.core(), Core::Array | Core::Slice | Core::DynArray | Core::EnumArray | Core::FixedDynArray | Core::MultiPointer) =>
            {
                (self.base_kind(inner), true)
            }
            k => (k, false),
        };
        match kind {
            Some(TypeKind::Array { len, elem } | TypeKind::EnumArray { len, elem, .. }) => {
                let p = if via_ptr {
                    self.expr(x)
                } else {
                    let v = self.val(x);
                    self.mem_of(v, xt)
                };
                (p, Some(self.iconst(Ty::I64, len)), elem)
            }
            // A slice or dynamic array: `data` at 0, `len` at 8.
            Some(TypeKind::Slice(elem) | TypeKind::DynArray(elem)) => {
                let p = if via_ptr {
                    self.expr(x)
                } else {
                    let v = self.val(x);
                    self.mem_of(v, xt)
                };
                (self.load(Ty::Ptr, p, 0), Some(self.load(Ty::I64, p, 8)), elem)
            }
            // `[dynamic; N]T` (M7): the inline data at 0, `len` after it.
            Some(TypeKind::FixedDynArray { cap, elem }) => {
                let p = if via_ptr {
                    self.expr(x)
                } else {
                    let v = self.val(x);
                    self.mem_of(v, xt)
                };
                let lo = self.fixed_len_at(cap, elem) as u32;
                (p, Some(self.load(Ty::I64, p, lo)), elem)
            }
            Some(TypeKind::MultiPointer(elem)) if via_ptr => {
                let p = self.expr(x);
                (self.load(Ty::Ptr, p, 0), None, elem)
            }
            Some(TypeKind::MultiPointer(elem)) => (self.expr(x), None, elem),
            _ => unreachable!("checked index operand"),
        }
    }

    /// Address of `x[i]` (with a bounds check where the length is known).
    fn index_addr(&mut self, x: &'a Expr, i: &'a Expr) -> ValueId {
        let it = self.ty(i);
        if self.has_cf(i) {
            // The index creates blocks: keep the operand's base and length in locals.
            let (base, len, elem) = self.seq(x);
            let bl = self.local_of(base);
            let ll = len.map(|n| self.local_of(n));
            let (iv, it) = self.index_operand(i, it);
            let iv = self.index_value(x, it, iv);
            let base = self.local_get(bl, Ty::Ptr);
            let len = ll.map(|l| self.local_get(l, Ty::I64));
            return self.elem_addr(base, len, elem, iv, Some(i.id.0));
        }
        let (base, len, elem) = self.seq(x);
        let (iv, it) = self.index_operand(i, it);
        let iv = self.index_value(x, it, iv);
        self.elem_addr(base, len, elem, iv, Some(i.id.0))
    }

    /// An index's value: a 128-bit index is converted to `int` (its low 64 bits, as
    /// upstream's conversion; M5.5: `core:math/big` indexes with its `_WORD`, an internal
    /// error).
    fn index_operand(&mut self, i: &'a Expr, it: TypeId) -> (ValueId, TypeId) {
        if is_wide(it) {
            let v = self.val(i);
            return (self.halves(v).0, TypeId::int(IntTy::Int));
        }
        (self.expr(i), it)
    }

    /// The element number of index value `iv` (of type `it`) into `x`: an enumerated
    /// array's index less its smallest value, subtracted in the enum's type before widening
    /// (upstream `lb_build_addr` for `Type_EnumeratedArray`, M5).
    fn index_value(&mut self, x: &'a Expr, it: TypeId, iv: ValueId) -> ValueId {
        let xt = self.ty(x);
        let xt = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => xt,
        };
        if let Some(TypeKind::EnumArray { min, .. }) = self.base_kind(xt)
            && min != 0
        {
            let mt = self.mt(it);
            let ty = self.sty(mt);
            let m = self.iconst(ty, min as u64);
            let d = self.arith_any(BinaryOp::Sub, mt, mt, iv, m);
            return self.widen_i64(it, d);
        }
        self.widen_i64(it, iv)
    }

    fn elem_addr(&mut self, base: ValueId, len: Option<ValueId>, elem: TypeId, iv: ValueId, at: Option<u32>) -> ValueId {
        if let Some(n) = len.filter(|_| !self.no_bc) {
            match at.and_then(|id| self.ck.check_locs.get(&self.ck.key(id)).cloned()) {
                // With the runtime: `runtime.bounds_check_error_*` reports and traps.
                Some(loc) => {
                    let (bl, il, nl) = (self.local_of(base), self.local_of(iv), self.local_of(n));
                    // M5.5: the runtime procedure is called only when the index is out of
                    // range (its own test, `uint(index) < uint(count)`, inlined); it reports
                    // and traps as before.
                    let (iv1, n1) = (self.local_get(il, Ty::I64), self.local_get(nl, Ty::I64));
                    let ok = self.b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: Ty::I64, a: iv1, b: n1 }, Ty::I8);
                    self.unless(ok, |s| {
                        let (iv2, n2) = (s.local_get(il, Ty::I64), s.local_get(nl, Ty::I64));
                        s.runtime_check("bounds_check_error", &loc, &[iv2, n2]);
                    });
                    let es = self.size(elem);
                    let (base, iv) = (self.local_get(bl, Ty::Ptr), self.local_get(il, Ty::I64));
                    return self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(iv), scale: es, off: 0 }, Ty::Ptr);
                }
                None => self.b.ins_void(InstKind::BoundsCheck { idx: iv, len: n }),
            }
        }
        let es = self.size(elem);
        self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(iv), scale: es, off: 0 }, Ty::Ptr)
    }

    // ------------------------------------------------------------- expressions

    /// Does evaluating `e` create blocks (short-circuit, ternary, diverging call, checked
    /// type assertion, bounds-checked index or slice)?
    fn has_cf(&self, e: &Expr) -> bool {
        if self.ck.const_of(e.id).is_some() {
            return false;
        }
        let any = |s: &Self, xs: &[ExprId]| xs.iter().any(|&x| s.has_cf(s.ex(x)));
        match e.kind {
            ExprKind::Paren(x)
            | ExprKind::InlineCall { x, .. }
            | ExprKind::Unary { x, .. }
            | ExprKind::Cast { x, .. }
            | ExprKind::AutoCast(x)
            | ExprKind::Transmute { x, .. } => self.has_cf(self.ex(x)),
            ExprKind::AddrOf(x) | ExprKind::Deref(x) | ExprKind::Selector { x, .. } => self.has_cf(self.ex(x)),
            ExprKind::Binary { op: BinaryOp::CmpAnd | BinaryOp::CmpOr, .. }
            | ExprKind::Ternary { .. }
            | ExprKind::TypeAssert { .. }
            | ExprKind::MaybeUnwrap(_)
            | ExprKind::OrReturn(_)
            | ExprKind::OrElse { .. }
            | ExprKind::OrBranch { .. } => true,
            ExprKind::Binary { l, r, .. } => self.has_cf(self.ex(l)) || self.has_cf(self.ex(r)),
            // A bounds check through the runtime branches around its call (M5.5).
            ExprKind::Index { x, i } => self.ck.check_locs.contains_key(&self.ck.key(i.0)) || self.has_cf(self.ex(x)) || self.has_cf(self.ex(i)),
            ExprKind::Slice { x, lo, hi } => {
                self.ck.check_locs.contains_key(&self.ck.key(e.id.0))
                    || self.has_cf(self.ex(x))
                    || lo.is_some_and(|l| self.has_cf(self.ex(l)))
                    || hi.is_some_and(|h| self.has_cf(self.ex(h)))
            }
            ExprKind::FieldValue { value, .. } => self.has_cf(self.ex(value)),
            ExprKind::Compound { elems, .. } => any(self, self.ls(elems)),
            ExprKind::WhenTernary { cond, then_, else_ } => {
                let t = matches!(self.ck.const_of(cond), Some(ConstVal::Bool(true)));
                self.has_cf(self.ex(if t { then_ } else { else_ }))
            }
            ExprKind::Call { callee, args } => match self.ck.call(e.id) {
                Some(CallTarget::Proc(p)) if self.ck.procs[p].diverging => true,
                // Lowered with a branch (`select`).
                Some(CallTarget::Builtin(
                    Builtin::Min | Builtin::Max | Builtin::Clamp | Builtin::Abs | Builtin::Intr(crate::check::intrinsics::Intr::Trap),
                )) => true,
                // Through a procedure value: the callee is evaluated too (M5.5:
                // `ops[0].f(7, 3)`, tests/issues/test_issue_global_proc_lits).
                Some(CallTarget::Indirect(_)) => self.has_cf(self.ex(callee)) || any(self, self.ls(args)),
                _ => any(self, self.ls(args)),
            },
            _ => false,
        }
    }

    /// Evaluate scalar expressions left to right.
    fn eval_list(&mut self, es: &[&'a Expr]) -> Vec<ValueId> {
        self.vals_list(es, None).into_iter().map(Self::scalar).collect()
    }

    /// Evaluate expressions left to right, converted to `tys` when given (assignment
    /// conversions such as union construction). A value that must survive the evaluation
    /// of a later operand that creates blocks is kept in a local or a slot.
    fn vals_list(&mut self, es: &[&'a Expr], tys: Option<&[TypeId]>) -> Vec<V> {
        // A value is kept (in memory) when a later element contains control flow. The last
        // such element after the first, found once (M6.5: each element used to rescan the
        // rest).
        let last_cf = es.get(1..).and_then(|rest| rest.iter().rposition(|x| self.has_cf(x))).map(|k| k + 1);
        if last_cf.is_none() {
            return es
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let t = tys.map_or_else(|| self.ty(e), |ts| ts[i]);
                    self.val_as(e, t)
                })
                .collect();
        }
        let mut out: Vec<Result<V, Kept>> = Vec::with_capacity(es.len());
        for (i, e) in es.iter().enumerate() {
            let t = tys.map_or_else(|| self.ty(e), |ts| ts[i]);
            let v = self.val_as(e, t);
            if last_cf.is_some_and(|k| i < k) {
                out.push(Err(self.keep(&[(v, t)])[0]));
            } else {
                out.push(Ok(v));
            }
        }
        out.into_iter()
            .map(|k| match k {
                Ok(v) => v,
                Err(k) => self.restore(k),
            })
            .collect()
    }

    fn expr(&mut self, e: &'a Expr) -> ValueId {
        Self::scalar(self.val(e))
    }

    /// Evaluate `x` of a selector call `x->f(..)` once (M7): its address (its own when the
    /// first argument is `&x`, else a copy of its value) is cached until the implicit
    /// argument reads it.
    fn arrow_receiver(&mut self, x: ExprId) {
        if self.arrow_cache.contains_key(&x.0) {
            return;
        }
        let xe = self.ex(x);
        let xt = self.ty(xe);
        let by_addr = self.ck.arrow_args.get(&self.ck.key(x.0)) == Some(&ArrowArg::ReceiverByAddr);
        let addr = if by_addr {
            match self.place(xe) {
                Place::Mem(p) => p,
                Place::Var(var) => self.var_addr(var),
                p => {
                    let v = self.load_place(p, xt);
                    self.mem_of(v, xt)
                }
            }
        } else {
            let v = self.val(xe);
            self.mem_of(v, xt)
        };
        let l = self.local_of(addr);
        self.arrow_cache.insert(x.0, l);
    }

    fn val(&mut self, e: &'a Expr) -> V {
        self.val_any(e).expect("expression produces a value")
    }

    /// The value of `e` converted to `target` (implicit conversions: union construction).
    fn val_as(&mut self, e: &'a Expr, target: TypeId) -> V {
        let from = self.ty(e);
        if target.core() == Core::Any && from.core() != Core::Any && from != TypeId::UNTYPED_NIL && from != TypeId::INVALID {
            return self.box_any(e, from);
        }
        let v = self.val(e);
        self.coerce(v, from, target)
    }

    /// A value of (or convertible to) `elem` in every element of the array or vector `to`:
    /// element 0 is stored, then the filled prefix is copied over the rest, doubling it
    /// (straight-line: `log2(len)` copies).
    fn broadcast(&mut self, v: V, from: TypeId, to: TypeId, len: u32, elem: TypeId) -> V {
        let ev = self.coerce(v, from, elem);
        // A 16-byte vector: one `dup` and one store (M7.5; lane-sized stores read back as
        // one 16-byte load stall store forwarding).
        if let (Some((l, _)), V::S(x)) = (self.v128_lanes(to), ev) {
            let r = self.b.ins(InstKind::VSplat { lanes: l, a: x }, Ty::V128);
            return self.v128_result(to, r);
        }
        let s = self.temp(to);
        let es = self.size(elem);
        if len == 0 {
            return V::M(self.slot_addr(s));
        }
        let p = self.slot_addr(s);
        self.store_mem(p, elem, ev);
        let mut filled = 1u32;
        while filled < len {
            let n = filled.min(len - filled);
            let base = self.slot_addr(s);
            let dst = self.ptr_add(base, filled * es);
            self.copy(dst, base, n * es);
            filled += n;
        }
        V::M(self.slot_addr(s))
    }

    fn coerce(&mut self, v: V, from: TypeId, to: TypeId) -> V {
        if from == to || to == TypeId::INVALID || from == TypeId::INVALID {
            return v;
        }
        // A union that is itself a variant of `to` (M5: `os.Error` in a `union { .., os.Error }`)
        // is stored like any other variant.
        let union_variant = from.core() == Core::Union
            && !self.tt.identical(from, to)
            && matches!(self.base_kind(to), Some(TypeKind::Union(u)) if u.variants.iter().any(|&x| self.tt.variant_matches(x, from)));
        if to.core() == Core::Union && (from.core() != Core::Union || union_variant) {
            if from == TypeId::UNTYPED_NIL {
                return self.zero_value(to);
            }
            // A constant broadcast into an array variant (M5.5 hardening).
            if !union_variant
                && let Some(TypeKind::Union(u)) = self.base_kind(to)
                && !u.variants.iter().any(|&x| self.tt.variant_matches(x, from))
                && let Some(av) =
                    u.variants.iter().copied().find(|&x| matches!(self.base_kind(x), Some(TypeKind::Array { elem, .. }) if self.tt.identical(elem, from)))
                && let Some(TypeKind::Array { len, elem }) = self.base_kind(av)
            {
                let a = self.broadcast(v, from, av, len as u32, elem);
                return self.make_union(to, av, a);
            }
            return self.make_union(to, from, v);
        }
        if self.agg(to) && from == TypeId::UNTYPED_NIL {
            return self.zero_value(to);
        }
        if let Some(TypeKind::Array { len, elem } | TypeKind::Simd { len, elem }) = self.base_kind(to)
            && !self.tt.same_base(from, to)
            && !self.tt.assignable(from, to)
        {
            return self.broadcast(v, from, to, len as u32, elem);
        }
        if to.core() == Core::Any && from.core() != Core::Any {
            return self.box_value(v, from);
        }
        // The real part of a complex or quaternion value: a converted constant (M5.5).
        if to.is_complex_like() && from.is_any_float() && !from.is_complex_like() {
            let (fm, tm) = (self.mt(from), self.mt(to));
            return self.ext_convert(fm, tm, v);
        }
        // A comparison (`bool`) to another boolean type (M5.5: an untyped boolean upstream).
        if from.is_boolean() && to.is_boolean() && !from.is_untyped() && !self.agg(to) {
            let (fm, tm) = (self.sty(from), self.sty(to));
            let s = Self::scalar(v);
            return V::S(self.bool_width(s, fm, tm));
        }
        // An integer or enum to another integer type: an `#any_int` argument (M5.5).
        let intish = |t: TypeId| t.native().is_integer() || t.core() == Core::Enum;
        if intish(from) && intish(to) && !from.is_untyped() && !self.tt.identical(from, to) {
            let (fm, tm) = (self.mt(from), self.mt(to));
            if from.is_endian() || to.is_endian() {
                return self.ext_convert(fm, tm, v);
            }
            if is_wide(from) || is_wide(to) {
                return self.wide_convert(from, to, v);
            }
            return V::S(self.convert(fm, tm, Self::scalar(v)));
        }
        // Through `using` fields (M5.5; M7.5: through `using` pointer fields too, see
        // `TypeTable::subtype_path`): the field's value, or its address when `to` is a
        // pointer to it.
        if matches!(from.core(), Core::Struct | Core::Pointer)
            && let Some(path) = self.tt.subtype_path(from, to)
        {
            let mut steps = path.steps.as_slice();
            let (mut addr, mut cur) = match (steps.first(), self.base_kind(from)) {
                (Some(SubStep::Deref), Some(TypeKind::Pointer(p))) => {
                    steps = &steps[1..];
                    (Self::scalar(v), p)
                }
                _ => (self.mem_of(v, from), from),
            };
            for &step in steps {
                match step {
                    SubStep::Field(i) => {
                        let off = self.tt.field_offsets(cur).expect("checked layout")[i] as u32;
                        let Some(TypeKind::Struct(st)) = self.base_kind(cur) else { unreachable!("a using field of a struct") };
                        addr = self.ptr_add(addr, off);
                        cur = st.fields[i].ty;
                    }
                    SubStep::Deref => {
                        let Some(TypeKind::Pointer(p)) = self.base_kind(cur) else { unreachable!("a using pointer field") };
                        addr = self.load(Ty::Ptr, addr, 0);
                        cur = p;
                    }
                }
            }
            if path.addr {
                return V::S(addr);
            }
            if !self.agg(to) {
                return self.load_mem(addr, to);
            }
            let s = self.temp(to);
            let d = self.slot_addr(s);
            self.store_mem(d, to, V::M(addr));
            return V::M(d);
        }
        v
    }

    fn val_any(&mut self, e: &'a Expr) -> Option<V> {
        let prev = guard::enter(e.span.lo);
        let v = self.val_any_at(e);
        guard::leave(prev);
        v
    }

    fn val_any_at(&mut self, e: &'a Expr) -> Option<V> {
        self.ensure_open();
        let t = self.ty(e);
        if let Some(v) = self.ck.const_of(e.id) {
            return Some(self.constant(t, v));
        }
        if !self.arrow_cache.is_empty()
            && let Some(&l) = self.arrow_cache.get(&e.id.0)
        {
            let p = self.local_get(l, Ty::Ptr);
            return Some(self.load_mem(p, t));
        }
        Some(match e.kind {
            ExprKind::Paren(x) | ExprKind::InlineCall { x, .. } => return self.val_any(self.ex(x)),
            ExprKind::WhenTernary { .. } => return self.val_any(self.strip(e)),
            ExprKind::Proc(_) => V::S(self.proc_addr(self.ck.proc_lits[&self.ck.key(e.id.0)])),
            ExprKind::OrReturn(_) | ExprKind::OrBranch { .. } => return self.multi(e).into_iter().next().map(|v| v.0),
            ExprKind::Context => {
                let p = self.ctx_ptr();
                self.load_mem(p, t)
            }
            ExprKind::OrElse { y, .. } if self.ck.load_fallbacks.contains(&self.ck.key(e.id.0)) => self.val_as(self.ex(y), t),
            ExprKind::OrElse { x, y } => self.or_else(self.ex(x), self.ex(y), t),
            // `#load_directory(..)` (M7): a slice of a static `[N]Load_Directory_File`.
            ExprKind::Directive { .. } if self.ck.load_dirs.contains_key(&self.ck.key(e.id.0)) => {
                let (st, n) = self.load_dir_static(self.ck.key(e.id.0));
                let data = if n == 0 { self.iconst(Ty::Ptr, 0) } else { self.b.ins(InstKind::StaticAddr(st), Ty::Ptr) };
                let r = self.temp(t);
                let p = self.slot_addr(r);
                self.store_at(Ty::Ptr, p, 0, data);
                let len = self.iconst(Ty::I64, n);
                self.store_at(Ty::I64, p, 8, len);
                V::M(p)
            }
            // `#location(..)` (M7).
            ExprKind::Directive { .. } if self.ck.locations.contains_key(&self.ck.key(e.id.0)) => {
                let loc = self.ck.locations[&self.ck.key(e.id.0)].clone();
                let s = self.location_value(&loc);
                V::M(self.slot_addr(s))
            }
            ExprKind::Ident(_) | ExprKind::Selector { .. } if !matches!(e.kind, ExprKind::Selector { .. }) || self.ck.ident(e.id).is_some() => {
                let sid = self.ck.ident(e.id).expect("resolved identifier");
                match self.ck.syms[sid].kind {
                    SymKind::Nil => return Some(self.zero_value(t)),
                    SymKind::Proc(pid) => return Some(V::S(self.proc_addr(pid))),
                    SymKind::ConstExpr { expr, inst, .. } => {
                        let saved = self.ck.inst.replace(inst);
                        let x = self.ex(expr);
                        let v = self.val_any(x);
                        // A value of the element type declared as an array (M5.5:
                        // `CONST_ARR : [4]Struct : Struct{MAGIC}`, tests/issues/test_issue_4364,
                        // copied 32 bytes from an 8-byte literal): broadcast it.
                        let xt = self.ty(x);
                        self.ck.inst.set(saved);
                        let arr = |l: &Self, t: TypeId| matches!(l.base_kind(t), Some(TypeKind::Array { .. } | TypeKind::Simd { .. }));
                        let broadcast = arr(self, t) && !arr(self, xt) && !xt.is_untyped();
                        // A literal of a `using` subtype (`C: Tile : Ground{..}`; M5.5
                        // hardening: a crash): the `using` field's value.
                        let subtype = xt.core() == Core::Struct && !self.tt.identical(xt, t) && self.tt.using_path(xt, t).is_some();
                        // A union constant held as its variant's value (M7.5 final audit).
                        let variant = t.core() == Core::Union && !self.tt.identical(xt, t);
                        return v.map(|v| if broadcast || subtype || variant { self.coerce(v, xt, t) } else { v });
                    }
                    _ => {}
                }
                let p = Place::Var(self.var_of(sid));
                self.load_place(p, t)
            }
            // `**x` with one field (M7): that field's value.
            ExprKind::Unary { op: UnaryOp::ExpandValues, x } => return self.expand_values(self.ex(x)).pop().map(|v| v.0),
            ExprKind::Unary { op: UnaryOp::BitNot, x } if self.tt.is_wide_bit_set(t) => {
                let v = self.val(self.ex(x));
                self.wbs_not(t, v)
            }
            ExprKind::Unary { op, x } if is_wide(t) => {
                let v = self.val(self.ex(x));
                self.wide_unary(op, v)
            }
            ExprKind::Unary { op, x } if t.is_complex_like() || self.mt(t).core() == Core::F16 => {
                let v = self.val_as(self.ex(x), t);
                if op == UnaryOp::Neg { self.float_like_neg(t, v) } else { v }
            }
            // Element by element on arrays and `#simd` vectors (M7).
            ExprKind::Unary { op, x } if self.vector_parts(t).is_some() => self.array_unary(op, self.ex(x), t),
            ExprKind::Unary { op, x } => {
                let v = self.expr(self.ex(x));
                V::S(self.unary_scalar(op, t, v))
            }
            ExprKind::Binary { op: op @ (BinaryOp::CmpAnd | BinaryOp::CmpOr), l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                // Booleans of any width may be mixed (M5.5): each operand is given the
                // result's width.
                let rty = self.sty(self.ty(e));
                let (lty, rrty) = (self.sty(self.ty(l)), self.sty(self.ty(r)));
                let res = self.b.new_local(rty);
                let lv = self.expr(l);
                let lw = self.bool_width(lv, lty, rty);
                self.b.ins_void(InstKind::LocalSet(res, lw));
                let rhs_b = self.b.new_block();
                let done = self.b.new_block();
                let (then_, else_) = if op == BinaryOp::CmpAnd { (rhs_b, done) } else { (done, rhs_b) };
                let c = self.bool_width(lv, lty, Ty::I8);
                self.b.terminate(Term::Br { cond: c, then_, else_ });
                self.b.switch_to(rhs_b);
                let rv = self.expr(r);
                let rw = self.bool_width(rv, rrty, rty);
                self.b.ins_void(InstKind::LocalSet(res, rw));
                self.jump(done);
                self.b.switch_to(done);
                V::S(self.local_get(res, rty))
            }
            ExprKind::Binary { op: op @ (BinaryOp::In | BinaryOp::NotIn), l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                let (lt, rt) = (self.ty(l), self.ty(r));
                let is_map = rt.core() == Core::Map || matches!(self.base_kind(rt), Some(TypeKind::Pointer(m)) if m.core() == Core::Map);
                let inside = if is_map {
                    self.map_has(l, r)
                } else if self.agg(rt) {
                    let ab = self.vals_list(&[l, r], None);
                    let p = self.mem_of(ab[1], rt);
                    self.wbs_has(rt, p, lt, Self::scalar(ab[0]))
                } else {
                    let ab = self.eval_list(&[l, r]);
                    self.bit_set_has(rt, ab[1], lt, ab[0])
                };
                if op == BinaryOp::In {
                    V::S(inside)
                } else {
                    let one = self.iconst(Ty::I8, 1);
                    V::S(self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: inside, b: one }, Ty::I8))
                }
            }
            // Element by element on arrays and `#simd` vectors (M7).
            ExprKind::Binary { op, l, r, .. } if !op.is_comparison() && self.vector_parts(t).is_some() => self.array_binary(op, self.ex(l), self.ex(r), t),
            ExprKind::Binary { op, l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                let lt = self.ty(l);
                let rt = self.ty(r);
                if op.is_comparison() {
                    // A variant compared with its union converts to the union (M5).
                    // M7.5: a union that is a variant of the other union converts to it.
                    let contains = |l: &Self, u: TypeId, v: TypeId| matches!(l.base_kind(u), Some(TypeKind::Union(un)) if un.variants.iter().any(|&x| l.tt.variant_matches(x, v)));
                    let both_unions = lt.core() == Core::Union && rt.core() == Core::Union && !self.tt.identical(lt, rt);
                    let ot = if lt.is_untyped() || (rt.core() == Core::Union && lt.core() != Core::Union) || (both_unions && contains(self, rt, lt)) {
                        rt
                    } else {
                        lt
                    };
                    let mixed_union = ot.core() == Core::Union
                        && (lt.core() != Core::Union || rt.core() != Core::Union || both_unions)
                        && !lt.is_untyped()
                        && !rt.is_untyped();
                    // An array compared with a scalar: the scalar is broadcast (M5.5, upstream
                    // `a.s6_addr == 0` in core:sys/posix was an internal error).
                    let is_arr = |t: TypeId| matches!(t.core(), Core::Array | Core::Simd);
                    let broadcast = is_arr(ot) && (!is_arr(lt) || !is_arr(rt));
                    let by_runtime = self.ck.cstring_cmps.get(&self.ck.key(l.id.0)).copied();
                    let ab =
                        if mixed_union || broadcast || by_runtime.is_some() { self.vals_list(&[l, r], Some(&[ot, ot])) } else { self.vals_list(&[l, r], None) };
                    if let Some(name) = by_runtime {
                        // Two `cstring`s, `string16`s or `cstring16`s, by contents (M5.5).
                        let r = self.runtime_call(name, vec![ab[0], ab[1]]);
                        V::S(Self::scalar(r[0].0))
                    } else if ot.is_endian() {
                        // In the native type (M5).
                        let (a, b) = (self.endian_to_native(ot, ab[0]), self.endian_to_native(ot, ab[1]));
                        V::S(self.compare_v(op, ot.native(), a, b))
                    } else {
                        V::S(self.compare_v(op, ot, ab[0], ab[1]))
                    }
                } else if t.is_complex_like() {
                    // M7: both operands of the result type (an untyped constant converts).
                    let ab = self.vals_list(&[l, r], Some(&[t, t]));
                    self.complex_arith(op, t, ab[0], ab[1])
                } else if t.is_endian() && !matches!(op, BinaryOp::Shl | BinaryOp::Shr) {
                    let ab = self.vals_list(&[l, r], None);
                    self.endian_arith(op, t, ab[0], ab[1])
                } else if matches!(op, BinaryOp::Shl | BinaryOp::Shr) && (t.is_endian() || rt.is_endian()) {
                    let ab = self.vals_list(&[l, r], None);
                    self.endian_shift(op, t, rt, ab[0], ab[1])
                } else if self.tt.is_wide_bit_set(t) {
                    let ab = self.vals_list(&[l, r], None);
                    self.wbs_arith(op, t, ab[0], ab[1])
                } else if is_wide(t) {
                    let ab = self.vals_list(&[l, r], None);
                    self.wide_arith(op, t, rt, ab[0], ab[1])
                } else if is_wide(rt) {
                    // A 128-bit shift amount.
                    let ab = self.vals_list(&[l, r], None);
                    let n = self.shift_amount(rt, ab[1]);
                    V::S(self.arith_any(op, t, TypeId::int(IntTy::Uint), Self::scalar(ab[0]), n))
                } else {
                    let ab = self.eval_list(&[l, r]);
                    V::S(self.arith_any(op, t, rt, ab[0], ab[1]))
                }
            }
            ExprKind::Ternary { cond, then_, else_ } => {
                let (cond, then_, else_) = (self.ex(cond), self.ex(then_), self.ex(else_));
                let tb = self.b.new_block();
                let eb = self.b.new_block();
                let done = self.b.new_block();
                if self.agg(t) {
                    let s = self.temp(t);
                    self.branch(cond, tb, eb);
                    for (blk, x) in [(tb, then_), (eb, else_)] {
                        self.b.switch_to(blk);
                        let v = self.val_as(x, t);
                        let p = self.slot_addr(s);
                        self.store_mem(p, t, v);
                        self.jump(done);
                    }
                    self.b.switch_to(done);
                    V::M(self.slot_addr(s))
                } else {
                    let ty = self.sty(t);
                    let res = self.b.new_local(ty);
                    self.branch(cond, tb, eb);
                    for (blk, x) in [(tb, then_), (eb, else_)] {
                        self.b.switch_to(blk);
                        let v = self.expr(x);
                        self.b.ins_void(InstKind::LocalSet(res, v));
                        self.jump(done);
                    }
                    self.b.switch_to(done);
                    V::S(self.local_get(res, ty))
                }
            }
            ExprKind::Cast { x, .. } | ExprKind::AutoCast(x) => self.conversion(self.ex(x), t),
            ExprKind::Transmute { x, .. } => {
                let x = self.ex(x);
                let from = self.ty(x);
                let v = self.val(x);
                let p = self.mem_of(v, from);
                // Through a temporary (the checker guarantees equal sizes).
                let size = self.size(from).max(self.size(t));
                let align = self.align(t).max(self.align(from));
                let s = self.raw_temp(size, align);
                let d = self.slot_addr(s);
                let fsize = self.size(from);
                self.copy(d, p, fsize);
                self.load_mem(d, t)
            }
            ExprKind::Call { args, .. } => match self.ck.call(e.id).expect("checked call") {
                CallTarget::Convert(to) => self.conversion(self.ex(self.ls(args)[0]), to),
                CallTarget::Builtin(Builtin::Intr(i)) => return self.intrinsic(i, e).into_iter().next().map(|x| x.0),
                CallTarget::Builtin(Builtin::TypeInfoOf) => self.type_info_of(e, self.ex(self.ls(args)[0])),
                CallTarget::Builtin(b @ (Builtin::Complex | Builtin::Quaternion)) => self.complex_value(b, self.ty(e), self.exprs(args)),
                CallTarget::Builtin(Builtin::SoaZip) => self.soa_zip(e),
                CallTarget::Builtin(Builtin::Swizzle) => self.swizzle_call(e),
                // `expand_values(x)` with one field (M7): that field's value.
                CallTarget::Builtin(Builtin::ExpandValues) => return self.expand_values(self.ex(self.ls(args)[0])).pop().map(|v| v.0),
                CallTarget::Builtin(Builtin::SoaUnzip) => return self.soa_unzip(e).into_iter().next().map(|x| x.0),
                CallTarget::Builtin(b) => self.builtin(b, self.exprs(args)),
                CallTarget::Proc(_) | CallTarget::Indirect(_) => return self.call_expr(e).into_iter().next().map(|x| x.0),
            },
            ExprKind::AddrOf(x) => {
                let x = self.ex(x);
                let xi = self.strip(x);
                if let ExprKind::Compound { .. } = xi.kind {
                    let xt = self.ty(xi);
                    let v = self.val(xi);
                    if let Some(st) = self.global_literal(xt) {
                        // A global's initializer (`g := &T{f()}`): the literal lives as long
                        // as the program (M5.5: tests/issues/test_issue_global_address_of_literal
                        // pointed into the startup procedure's stack).
                        let p = self.b.ins(InstKind::StaticAddr(st), Ty::Ptr);
                        self.store_mem(p, xt, v);
                        V::S(p)
                    } else {
                        V::S(self.mem_of(v, xt))
                    }
                } else if let ExprKind::Index { x: m, i } = xi.kind
                    && self.is_map_index(xi)
                {
                    V::S(self.map_get_ptr(self.ex(m), self.ex(i)))
                } else if self.is_soa_elem(xi) {
                    // `&s[i]` and `&v` of an `#soa` element variable (M7.5): an `#soa` pointer `{data: ^S, index}`.
                    let Place::Soa { base, idx, .. } = self.place(xi) else { unreachable!("an #soa element") };
                    V::M(self.soa_ptr_value(base, idx))
                } else if let ExprKind::TypeAssert { x: u, .. } | ExprKind::MaybeUnwrap(u) = xi.kind {
                    // `&u.(T)` (M5.5): the checked data pointer, into the union itself.
                    let t = self.ty(xi);
                    V::S(self.checked_assert(e, self.ex(u), t, true))
                } else {
                    V::S(self.addr_of_place(x))
                }
            }
            ExprKind::Deref(_) | ExprKind::Selector { .. } | ExprKind::ArrowSel { .. } | ExprKind::Index { .. } => {
                let p = self.place(e);
                self.load_place(p, t)
            }
            // The implicit first argument of `x->f(..)` (M7): `x` as evaluated for the
            // callee, dereferenced or by address as checked.
            ExprKind::ArrowArg(x) => {
                let xe = self.ex(x);
                let adj = self.ck.arrow_args.get(&self.ck.key(e.id.0)).copied().unwrap_or(ArrowArg::Value);
                let v = match adj {
                    ArrowArg::Deref => {
                        let p = self.expr(xe);
                        self.load_mem(p, t)
                    }
                    ArrowArg::AddrOf => V::S(self.addr_of_place(xe)),
                    ArrowArg::Value | ArrowArg::ReceiverByAddr => self.val(xe),
                };
                self.arrow_cache.remove(&x.0);
                v
            }
            ExprKind::Slice { x, lo, hi } => self.slice(e, self.ex(x), lo.map(|l| self.ex(l)), hi.map(|h| self.ex(h))),
            ExprKind::Compound { elems, .. } => self.compound(e, self.ls(elems)),
            ExprKind::TypeAssert { x, .. } | ExprKind::MaybeUnwrap(x) => {
                // The single-value form fails when the value holds another type: with the
                // runtime, through `runtime.type_assertion_check2_*` (upstream
                // `lb_emit_union_cast`/`lb_emit_any_cast`), which reports and traps;
                // in subset mode, a trap.
                let p = self.checked_assert(e, self.ex(x), t, false);
                if self.agg(t) {
                    // A copy, so later changes to the union do not show through.
                    let s = self.temp(t);
                    let d = self.slot_addr(s);
                    let size = self.size(t);
                    self.copy(d, p, size);
                    V::M(d)
                } else {
                    self.load_mem(p, t)
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::HexFloat(_) | ExprKind::Rune(_) | ExprKind::Str(_) => {
                unreachable!("literal without a constant value")
            }
            _ => {
                guard::fail(e.span.lo, "Vili cannot lower this expression yet".into());
                self.zero_value(t)
            }
        })
    }

    /// The two-value type assertion `v, ok := u.(T)`: the payload when the tag matches,
    /// otherwise the zero value.
    fn type_assert_ok(&mut self, x: &'a Expr, t: TypeId) -> Vec<(V, TypeId)> {
        let (ok, p, _) = self.assert_parts(x, t, false);
        let s = self.temp(t);
        let d = self.slot_addr(s);
        let size = self.size(t);
        self.memzero(d, size);
        let pl = self.local_of(p);
        let okl = self.local_of(ok);
        let (yes, done) = (self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond: ok, then_: yes, else_: done });
        self.b.switch_to(yes);
        let d = self.slot_addr(s);
        let p = self.local_get(pl, Ty::Ptr);
        self.copy(d, p, size);
        self.b.terminate(Term::Jump(done));
        self.b.switch_to(done);
        let d = self.slot_addr(s);
        let okv = self.local_get(okl, Ty::I8);
        vec![(self.load_mem(d, t), t), (V::S(okv), TypeId::BOOL)]
    }

    /// For `x.(T)`: whether `x` (a union or an `any`) holds a `T`, the address of the
    /// payload (meaningful only when it does), and the typeid a failure reports as the
    /// source (the union's; the `any`'s dynamic type).
    /// The single-value assertion `x.(t)` (or `x.?`) at `e`: the address of its data once
    /// the check has passed. The single-value form fails when the value holds another type:
    /// with the runtime, through `runtime.type_assertion_check2_*` (upstream
    /// `lb_emit_union_cast`/`lb_emit_any_cast`), which reports and traps; in subset mode, a
    /// trap. With `in_place` (`&u.(T)` at `e`, M5.5), an addressable union is pointed into
    /// rather than copied, and a failure reports through `runtime.type_assertion_check_*`
    /// (upstream `lb_build_unary_and`: without the actual type).
    fn checked_assert(&mut self, e: &'a Expr, x: &'a Expr, t: TypeId, in_place: bool) -> ValueId {
        let (ok, p, from) = self.assert_parts(x, t, in_place);
        let pl = self.local_of(p);
        if let Some(loc) = self.ck.check_locs.get(&self.ck.key(e.id.0)).cloned() {
            let to = self.tt.typeid_of(t);
            let to = self.iconst(Ty::I64, to);
            if in_place {
                self.runtime_check_ok("type_assertion_check", ok, &loc, &[(V::S(from), TypeId::TYPEID), (V::S(to), TypeId::TYPEID)]);
            } else {
                let data = self.local_get(pl, Ty::Ptr);
                self.runtime_check_ok(
                    "type_assertion_check2",
                    ok,
                    &loc,
                    &[(V::S(from), TypeId::TYPEID), (V::S(to), TypeId::TYPEID), (V::S(data), TypeId::RAWPTR)],
                );
            }
        } else {
            let (good, bad) = (self.b.new_block(), self.b.new_block());
            self.b.terminate(Term::Br { cond: ok, then_: good, else_: bad });
            self.b.switch_to(bad);
            self.b.terminate(Term::Unreachable);
            self.b.switch_to(good);
        }
        self.local_get(pl, Ty::Ptr)
    }

    fn assert_parts(&mut self, x: &'a Expr, t: TypeId, in_place: bool) -> (ValueId, ValueId, ValueId) {
        let xt = self.ty(x);
        // Through a pointer to the union or `any` (M5.5): it points at the value.
        let through = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Union | Core::Any) => Some(inner),
            _ => None,
        };
        let (xt, p) = match through {
            Some(inner) => {
                let v = self.expr(x);
                (inner, Some(v))
            }
            None => (xt, None),
        };
        let p = if let Some(p) = p {
            p
        } else if in_place && xt.core() != Core::Any && self.ck.addressable_asserts.contains(&self.ck.key(x.id.0)) {
            self.addr_of_place(x)
        } else {
            let xv = self.val(x);
            self.mem_of(xv, xt)
        };
        if xt.core() == Core::Any {
            let id = self.load(Ty::I64, p, 8);
            let want = self.tt.typeid_of(t);
            let want = self.iconst(Ty::I64, want);
            let ok = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: id, b: want }, Ty::I8);
            let data = self.load(Ty::Ptr, p, 0);
            return (ok, data, id);
        }
        // `.(Type_Info_X)` on `Type_Info.variant` (M7.5): the variant `^Type_Info_X`, and the
        // value it points to.
        let vs = match self.base_kind(xt) {
            Some(TypeKind::Union(u)) => u.variants.to_vec(),
            _ => Vec::new(),
        };
        if !vs.contains(&t) {
            let pt = self.tt.pointer(t);
            if vs.contains(&pt) {
                let ok = self.has_variant(xt, p, pt);
                let from = self.tt.typeid_of(xt);
                let from = self.iconst(Ty::I64, from);
                let data = self.load(Ty::Ptr, p, 0);
                return (ok, data, from);
            }
        }
        let ok = self.has_variant(xt, p, t);
        let from = self.tt.typeid_of(xt);
        let from = self.iconst(Ty::I64, from);
        (ok, p, from)
    }

    /// `**x` (M7): each field (or element) of `x`, loaded from one evaluation of it.
    fn expand_values(&mut self, x: &'a Expr) -> Vec<(V, TypeId)> {
        let xt = self.ty(x);
        let v = self.val(x);
        let p = self.mem_of(v, xt);
        let parts: Vec<(u64, TypeId)> = match self.base_kind(xt) {
            Some(TypeKind::Struct(st)) => {
                let offs = self.tt.field_offsets(xt).expect("checked layout");
                st.fields.iter().zip(offs.iter()).map(|(f, &o)| (o, f.ty)).collect()
            }
            Some(TypeKind::Array { len, elem }) => {
                let es = self.tt.size_of(elem).expect("checked layout");
                (0..len).map(|i| (i * es, elem)).collect()
            }
            _ => unreachable!("checked"),
        };
        // The values are copied out first: `a, b = **s` may assign to `s`'s own fields.
        let vals: Vec<(V, TypeId)> = parts
            .into_iter()
            .map(|(o, t)| {
                let a = self.ptr_add(p, o as u32);
                (self.load_mem(a, t), t)
            })
            .collect();
        let kept = self.keep(&vals);
        kept.into_iter().zip(vals).map(|(k, (_, t))| (self.restore(k), t)).collect()
    }

    /// The several values of a multi-value expression (a call with several results, or
    /// the two-value type assertion).
    fn multi(&mut self, e: &'a Expr) -> Vec<(V, TypeId)> {
        let inner = self.strip(e);
        match inner.kind {
            ExprKind::OrReturn(x) => return self.or_return(self.ex(x)),
            ExprKind::OrBranch { x, is_continue, label } => return self.or_branch(self.ex(x), is_continue, label),
            // `a, b := f() or_else g()` with several values (M7).
            ExprKind::OrElse { x, y } if self.ty(inner) == TypeId::INVALID && !self.ck.load_fallbacks.contains(&self.ck.key(inner.id.0)) => {
                return self.or_else_multi(self.ex(x), self.ex(y));
            }
            _ => {}
        }
        if let ExprKind::TypeAssert { x, .. } | ExprKind::MaybeUnwrap(x) = inner.kind
            && self.ck.ok_asserts.contains(&self.ck.key(inner.id.0))
        {
            let t = self.ty(inner);
            return self.type_assert_ok(self.ex(x), t);
        }
        if let ExprKind::Index { x, i } = inner.kind
            && self.ck.ok_asserts.contains(&self.ck.key(inner.id.0))
        {
            return self.map_index_ok(self.ex(x), self.ex(i));
        }
        // `&u.(T)` with two values (M7): no failure report; nil when it does not hold `T`.
        if let ExprKind::AddrOf(a) = inner.kind
            && self.ck.ok_asserts.contains(&self.ck.key(inner.id.0))
            && let ExprKind::TypeAssert { x: u, .. } | ExprKind::MaybeUnwrap(u) = self.strip(self.ex(a)).kind
        {
            let t = self.ty(inner);
            let at = self.ty(self.strip(self.ex(a)));
            let (ok, p, _) = self.assert_parts(self.ex(u), at, true);
            let (okl, pl) = (self.local_of(ok), self.local_of(p));
            let (ok, p) = (self.local_get(okl, Ty::I8), self.local_get(pl, Ty::Ptr));
            let z = self.iconst(Ty::Ptr, 0);
            let p = self.select(ok, p, z, Ty::Ptr);
            let ok = self.local_get(okl, Ty::I8);
            return vec![(V::S(p), t), (V::S(ok), TypeId::BOOL)];
        }
        if let ExprKind::Unary { op: UnaryOp::ExpandValues, x } = inner.kind {
            return self.expand_values(self.ex(x));
        }
        // `&m[k]` with two values (M7, upstream `lb_build_unary_and`): the element's
        // address and whether it is not nil.
        if let ExprKind::AddrOf(a) = inner.kind
            && self.ck.ok_asserts.contains(&self.ck.key(inner.id.0))
            && let ExprKind::Index { x, i } = self.strip(self.ex(a)).kind
        {
            let t = self.ty(inner);
            let p = self.map_get_ptr(self.ex(x), self.ex(i));
            let z = self.iconst(Ty::Ptr, 0);
            let ok = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::Ptr, a: p, b: z }, Ty::I8);
            return vec![(V::S(p), t), (V::S(ok), TypeId::BOOL)];
        }
        self.call_expr(inner)
    }

    fn conversion(&mut self, x: &'a Expr, to: TypeId) -> V {
        let from = self.ty(x);
        // An explicit conversion of a constant to a union stays a constant upstream
        // (`check_cast`), emitted with its tag: `Inner(Gen.None)` is not nil (M5).
        if to.core() == Core::Union && from.core() != Core::Union && from != TypeId::UNTYPED_NIL && self.ck.const_of(x.id).is_some() {
            let vt = if from.is_untyped() { from.default_type() } else { from };
            let v = self.val_as(x, vt);
            return self.make_union_ex(to, vt, v, false);
        }
        // A basic constant cast to an array type (M5, `([3]f32)(1.5)`): a run-time value,
        // the constant converted to the element type in every element.
        // A non-constant scalar to an array or `#simd` type the same way (M7).
        if let Some(TypeKind::Array { len, elem } | TypeKind::Simd { len, elem }) = self.base_kind(to)
            && !self.agg(from)
        {
            let v = self.val(x);
            let ev = if from == elem {
                v
            } else {
                let (fm, em) = (self.mt(from), self.mt(elem));
                V::S(self.convert(fm, em, Self::scalar(v)))
            };
            return self.broadcast(ev, elem, to, len as u32, elem);
        }
        // `#simd` to `#simd` of the same length (M7): lane by lane.
        if let (Some(TypeKind::Simd { len, elem: fe }), Some(TypeKind::Simd { elem: te, .. })) = (self.base_kind(from), self.base_kind(to))
            && from != to
            && !self.tt.identical(fe, te)
        {
            let v = self.val(x);
            let src = self.mem_of(v, from);
            let sl = self.local_of(src);
            let s = self.temp(to);
            let (fm, tm) = (self.mt(fe), self.mt(te));
            let (fs, ts) = (self.size(fe), self.size(te));
            let (fty, tty) = (self.sty(fe), self.sty(te));
            for k in 0..len as u32 {
                let p = self.local_get(sl, Ty::Ptr);
                let e = self.load(fty, p, k * fs);
                let c = self.convert(fm, tm, e);
                let d = self.slot_addr(s);
                self.store_at(tty, d, k * ts, c);
            }
            return V::M(self.slot_addr(s));
        }
        let v = self.val(x);
        // A `bit_field` converts as its backing type's core type (M7, upstream `core_type`):
        // the same bits, then (for an integer backing) a numeric conversion.
        if from.core() == Core::BitField || to.core() == Core::BitField {
            let core = |s: &Self, t: TypeId| match s.base_kind(t) {
                Some(TypeKind::BitField(b)) => s.tt.base(b.backing).unwrap_or(b.backing),
                _ => t,
            };
            let (fc, tc) = (core(self, from), core(self, to));
            let mut v = v;
            if from.core() == Core::BitField {
                let p = self.mem_of(v, from);
                let size = self.size(from);
                let align = self.align(from);
                let s = self.raw_temp(size, align);
                let d = self.slot_addr(s);
                self.copy(d, p, size);
                v = self.load_mem(d, fc);
            }
            if !self.tt.identical(fc, tc) {
                v = self.convert_value(v, fc, tc);
            }
            if to.core() != Core::BitField {
                return v;
            }
            let s = self.temp(to);
            let d = self.slot_addr(s);
            self.store_mem(d, tc, v);
            return V::M(self.slot_addr(s));
        }
        self.convert_value(v, from, to)
    }

    /// The value `v` of type `from` converted to `to` (no constants, unions or broadcasts).
    fn convert_value(&mut self, v: V, from: TypeId, to: TypeId) -> V {
        // M5: `f16`, endian-specific, complex and quaternion types.
        let ext = |t: TypeId| t.is_endian() || t.is_complex_like() || t.core() == Core::F16;
        if ext(from) || ext(to) {
            let (fm, tm) = (self.mt(from), self.mt(to));
            return self.ext_convert(fm, tm, v);
        }
        if is_wide(from) || is_wide(to) {
            return self.wide_convert(from, to, v);
        }
        if from.core() == Core::Cstring && to.core() == Core::String {
            // Upstream `lb_emit_conv`: `runtime.cstring_to_string` (nil gives "").
            return self.runtime_call("cstring_to_string", vec![v]).swap_remove(0).0;
        }
        if from.core() == Core::Cstring16 && to.core() == Core::String16 {
            return self.runtime_call("cstring16_to_string16", vec![v]).swap_remove(0).0;
        }
        if self.agg(to) || self.agg(from) {
            return self.coerce(v, from, to);
        }
        let v = Self::scalar(v);
        let (fm, tm) = (self.mt(from), self.mt(to));
        let (fo, to_) = (self.sty(from), self.sty(to));
        match (fo, to_) {
            (Ty::Ptr, Ty::Ptr) => V::S(v),
            (Ty::Ptr, t2) => {
                let w = self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: v }, Ty::I64);
                V::S(if t2 == Ty::I64 { w } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: t2, a: w }, t2) })
            }
            (f2, Ty::Ptr) => {
                let w = if f2 == Ty::I64 { v } else { self.convert(fm, TypeId::int(IntTy::Uintptr), v) };
                V::S(self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: w }, Ty::Ptr))
            }
            _ => V::S(self.convert(fm, tm, v)),
        }
    }

    // ------------------------------------------------------------- aggregates

    /// In the startup procedure (globals' initializers), a fresh zeroed static for a
    /// literal of type `t` whose address is kept (`&T{..}`, a slice literal's elements),
    /// as upstream gives them global storage. None elsewhere.
    pub(super) fn global_literal(&mut self, t: TypeId) -> Option<oir::StaticId> {
        if self.ck.procs[self.pid].link_name != "__$startup_runtime" {
            return None;
        }
        let (size, align) = (self.size(t), self.align(t));
        let n = self.m.statics.len();
        self.m.statics.push(oir::Static { name: format!("__vili$global_literal{n}"), size, align, init: Vec::new(), relocs: Vec::new(), thread_local: false });
        Some(oir::StaticId(n as u32))
    }

    /// The elements of an array-like literal, in order: (first index, count, element
    /// expression, whether it is a call giving one element per result). A ranged element
    /// (`lo..=hi = v`) covers `count` elements with one value; positional elements after a
    /// multi-value call have their index in `field_elems` (M7.5).
    fn lit_places(&self, elems: &'a [ExprId]) -> Vec<(u64, u64, &'a Expr, bool)> {
        elems
            .iter()
            .enumerate()
            .map(|(k, &el)| {
                let key = self.ck.key(el.0);
                let (idx, ve) = match self.ex(el).kind {
                    ExprKind::FieldValue { value, .. } => (*self.ck.field_elems.get(&key).expect("checked index") as u64, self.ex(value)),
                    _ => (self.ck.field_elems.get(&key).map_or(k as u64, |&i| i as u64), self.ex(el)),
                };
                let n = self.ck.field_ranges.get(&key).copied().unwrap_or(1) as u64;
                (idx, n, ve, self.ck.multi_elems.contains(&key))
            })
            .collect()
    }

    /// The number of elements literal elements give (the highest index set plus one).
    fn lit_count(places: &[(u64, u64, &'a Expr, bool)]) -> u64 {
        places.iter().map(|&(i, n, _, _)| i + n).max().unwrap_or(0)
    }

    /// Store literal elements of type `elem` into the array at the address held in local
    /// `base`, in order: a ranged element's value is evaluated once, a multi-value call
    /// gives one element per result (M7.5).
    fn store_lit_elems(&mut self, base: LocalId, elem: TypeId, places: Vec<(u64, u64, &'a Expr, bool)>) {
        let es = self.size(elem);
        for (idx, n, ve, multi) in places {
            if multi {
                for (j, (v, from)) in self.multi(ve).into_iter().enumerate() {
                    let v = self.coerce(v, from, elem);
                    let b = self.local_get(base, Ty::Ptr);
                    let dst = self.ptr_add(b, (idx as u32 + j as u32) * es);
                    self.store_mem(dst, elem, v);
                }
                continue;
            }
            let v = self.val_as(ve, elem);
            for j in 0..n {
                let b = self.local_get(base, Ty::Ptr);
                let dst = self.ptr_add(b, (idx + j) as u32 * es);
                self.store_mem(dst, elem, v);
            }
        }
    }

    fn compound(&mut self, e: &'a Expr, elems: &'a [ExprId]) -> V {
        let t = self.ty(e);
        if t.core() == Core::Any {
            // `any{data, id}` (M5): the two words of an `any`.
            let s = self.temp(t);
            let p = self.slot_addr(s);
            self.memzero(p, 16);
            for &el in elems {
                let idx = *self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked field");
                let ve = match self.ex(el).kind {
                    ExprKind::FieldValue { value, .. } => self.ex(value),
                    _ => self.ex(el),
                };
                let fty = if idx == 0 { TypeId::RAWPTR } else { TypeId::TYPEID };
                let v = self.val_as(ve, fty);
                let p = self.slot_addr(s);
                let dst = self.ptr_add(p, idx * 8);
                self.store_mem(dst, fty, v);
            }
            return V::M(self.slot_addr(s));
        }
        // `#soa[N]T{..}` (M7.5): each element, as in a `[N]T` literal, stored into the
        // columns.
        if let Some((soa, _)) = self.soa_info(t) {
            let s = self.temp(t);
            let size = self.size(t);
            let p = self.slot_addr(s);
            self.memzero(p, size);
            let bl = self.local_of(p);
            let mut len = 0u64;
            for (idx, n, ve, multi) in self.lit_places(elems) {
                let vals: Vec<V> = if multi {
                    self.multi(ve).into_iter().map(|(v, from)| self.coerce(v, from, soa.elem)).collect()
                } else {
                    let v = self.val_as(ve, soa.elem);
                    vec![v; n as usize]
                };
                len = len.max(idx + vals.len() as u64);
                for (j, v) in vals.into_iter().enumerate() {
                    let iv = self.iconst(Ty::I64, idx + j as u64);
                    let il = self.local_of(iv);
                    self.soa_store(t, bl, il, v);
                }
            }
            // `#soa[dynamic; N]T{..}` (M7.5): its length is the elements given (upstream: as
            // `[dynamic; N]T{..}`, up to the last index).
            if soa.kind == crate::types::SoaKind::FixedDynamic {
                let (_, cols) = self.soa_info(t).expect("an #soa array");
                let off = self.tt.field_offsets(t).expect("checked layout")[cols] as u32;
                let p = self.slot_addr(s);
                let n = self.iconst(Ty::I64, len);
                self.store_at(Ty::I64, p, off, n);
            }
            return V::M(self.slot_addr(s));
        }
        match self.base_kind(t) {
            Some(TypeKind::Struct(st)) => {
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let offs = self.tt.field_offsets(t).expect("checked layout");
                for &el in elems {
                    let ve = match self.ex(el).kind {
                        ExprKind::FieldValue { value, .. } => self.ex(value),
                        _ => self.ex(el),
                    };
                    // A field of a `using` bit_field field (M7).
                    if let Some(&(off, bt, index)) = self.ck.promoted_bits.get(&self.ck.key(el.0)) {
                        let Some(TypeKind::BitField(bf)) = self.base_kind(bt) else { unreachable!("a bit_field") };
                        let fty = bf.fields[index as usize].ty;
                        let v = self.val_as(ve, fty);
                        let p = self.slot_addr(s);
                        let dst = self.ptr_add(p, off as u32);
                        self.bit_field_store(dst, bt, index, v);
                        continue;
                    }
                    // A field reached through `using` fields (M5.5 hardening).
                    if let Some(&(off, fty)) = self.ck.promoted_elems.get(&self.ck.key(el.0)) {
                        let v = self.val_as(ve, fty);
                        let p = self.slot_addr(s);
                        let dst = self.ptr_add(p, off as u32);
                        self.store_mem(dst, fty, v);
                        continue;
                    }
                    let idx = *self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked field") as usize;
                    // A call with several results: one field each (M5.5 hardening).
                    if self.ck.multi_elems.contains(&self.ck.key(el.0)) {
                        for (j, (v, from)) in self.multi(ve).into_iter().enumerate() {
                            let fty = st.fields[idx + j].ty;
                            let v = self.coerce(v, from, fty);
                            let p = self.slot_addr(s);
                            let dst = self.ptr_add(p, offs[idx + j] as u32);
                            self.store_mem(dst, fty, v);
                        }
                        continue;
                    }
                    let fty = st.fields[idx].ty;
                    let v = self.val_as(ve, fty);
                    let p = self.slot_addr(s);
                    let dst = self.ptr_add(p, offs[idx] as u32);
                    self.store_mem(dst, fty, v);
                }
                V::M(self.slot_addr(s))
            }
            // A 16-byte `#simd` literal of scalar elements (M7.5): built in a vector register
            // (lane-sized stores read back as one 16-byte load stall store forwarding). The
            // elements are evaluated first, in order, into locals: they may create blocks.
            Some(TypeKind::Simd { elem, .. })
                if let Some((l, _)) = self.v128_lanes(t)
                    && let places = self.lit_places(elems)
                    && places.iter().all(|p| !p.3) =>
            {
                let mut lanes = Vec::with_capacity(places.len());
                for (idx, n, ve, _) in places {
                    let v = self.val_as(ve, elem);
                    let x = Self::scalar(v);
                    lanes.push((idx, n, self.local_of(x)));
                }
                let z = self.iconst(Ty::I8, 0);
                let mut r = self.b.ins(InstKind::VSplat { lanes: Lanes::I8x16, a: z }, Ty::V128);
                for (idx, n, loc) in lanes {
                    let x = self.local_get(loc, l.lane());
                    for j in idx..idx + n {
                        r = self.b.ins(InstKind::VInsert { lanes: l, v: r, lane: j as u8, a: x }, Ty::V128);
                    }
                }
                self.v128_result(t, r)
            }
            Some(TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } | TypeKind::EnumArray { elem, .. }) => {
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let bl = self.local_of(p);
                let places = self.lit_places(elems);
                self.store_lit_elems(bl, elem, places);
                V::M(self.slot_addr(s))
            }
            // `[dynamic; N]T` (M7): the elements inline, `len` the highest index set plus
            // one (upstream `cl->max_count`).
            Some(TypeKind::FixedDynArray { cap, elem }) => {
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let places = self.lit_places(elems);
                let count = Self::lit_count(&places);
                let bl = self.local_of(p);
                self.store_lit_elems(bl, elem, places);
                let lo = self.fixed_len_at(cap, elem) as u32;
                let nv = self.iconst(Ty::I64, count);
                let p = self.slot_addr(s);
                self.store_at(Ty::I64, p, lo, nv);
                V::M(self.slot_addr(s))
            }
            // `[]T{}` is the nil slice, as upstream (M7.5: Vili pointed it at an empty stack
            // array, so `delete` of it freed a stack address; found by `vili test`'s tracking
            // allocator in tests/core/encoding/hxa).
            Some(TypeKind::Slice(_)) if elems.is_empty() => {
                let r = self.temp(t);
                let rp = self.slot_addr(r);
                self.memzero(rp, 16);
                V::M(self.slot_addr(r))
            }
            Some(TypeKind::Slice(elem)) => {
                let places = self.lit_places(elems);
                let n = Self::lit_count(&places);
                let at = self.tt.array(n, elem);
                // In a global's initializer the elements live as long as the program (M5.5:
                // tests/issues/test_issue_global_proc_lits pointed into the startup
                // procedure's stack); elsewhere in the procedure's frame.
                let st = self.global_literal(at);
                let s = if st.is_none() { Some(self.temp(at)) } else { None };
                let addr = |l: &mut Self| match (st, s) {
                    (Some(st), _) => l.b.ins(InstKind::StaticAddr(st), Ty::Ptr),
                    (None, Some(s)) => l.slot_addr(s),
                    (None, None) => unreachable!(),
                };
                let size = self.size(at);
                let p = addr(self);
                self.memzero(p, size);
                let p = addr(self);
                let bl = self.local_of(p);
                self.store_lit_elems(bl, elem, places);
                let r = self.temp(t);
                let rp = self.slot_addr(r);
                let d = addr(self);
                let nv = self.iconst(Ty::I64, n);
                self.store_at(Ty::Ptr, rp, 0, d);
                self.store_at(Ty::I64, rp, 8, nv);
                V::M(rp)
            }
            Some(TypeKind::BitSet { elem, lo, .. }) if self.agg(t) => self.wbs_literal(t, elem, lo, &elems.iter().map(|&el| self.ex(el)).collect::<Vec<_>>()),
            Some(TypeKind::BitSet { elem, lo, .. }) => {
                let ty = self.sty(t);
                let acc = self.b.new_local(Ty::I64);
                let z = self.iconst(Ty::I64, 0);
                self.b.ins_void(InstKind::LocalSet(acc, z));
                for &el in elems {
                    let v = self.expr(self.ex(el));
                    let v = self.widen_i64(elem, v);
                    let lov = self.iconst(Ty::I64, lo as u64);
                    let k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: v, b: lov }, Ty::I64);
                    let one = self.iconst(Ty::I64, 1);
                    let bit = self.b.ins(InstKind::Bin { op: BinOp::Shl, ty: Ty::I64, a: one, b: k }, Ty::I64);
                    let cur = self.local_get(acc, Ty::I64);
                    let n = self.b.ins(InstKind::Bin { op: BinOp::Or, ty: Ty::I64, a: cur, b: bit }, Ty::I64);
                    self.b.ins_void(InstKind::LocalSet(acc, n));
                }
                let r = self.local_get(acc, Ty::I64);
                V::S(if ty == Ty::I64 { r } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: ty, a: r }, ty) })
            }
            _ if elems.is_empty() => self.zero_value(t),
            // `bit_field` literals (M7): zeroed, then each field written in place. All values
            // are evaluated first, in order.
            Some(TypeKind::BitField(bf)) => {
                let mut vals = Vec::with_capacity(elems.len());
                for &el in elems {
                    let ExprKind::FieldValue { value, .. } = self.ex(el).kind else { unreachable!("checked: field = value") };
                    let idx = *self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked field");
                    let fty = bf.fields[idx as usize].ty;
                    let v = self.val_as(self.ex(value), fty);
                    vals.push((idx, self.keep(&[(v, fty)])[0]));
                }
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                for (idx, k) in vals {
                    let v = self.restore(k);
                    let p = self.slot_addr(s);
                    self.bit_field_store(p, t, idx, v);
                }
                V::M(self.slot_addr(s))
            }
            Some(TypeKind::DynArray(elem)) => self.dynamic_array_literal(e, t, elem, elems),
            Some(TypeKind::Map { .. }) => self.map_literal(e, t, elems),
            _ => unreachable!("checked compound literal"),
        }
    }

    /// `[dynamic]T{...}` (M7, upstream `lb_build_addr_compound_lit` `Type_DynamicArray`):
    /// `__dynamic_array_reserve` for the element count (the highest index set plus one),
    /// the elements built in a local array, then `__dynamic_array_append` of all of them.
    fn dynamic_array_literal(&mut self, e: &'a Expr, t: TypeId, elem: TypeId, elems: &'a [ExprId]) -> V {
        let placed = self.lit_places(elems);
        let count = Self::lit_count(&placed);
        let (es, ea) = (self.size(elem), self.align(elem));
        let s = self.temp(t);
        let size = self.size(t);
        let p = self.slot_addr(s);
        self.memzero(p, size);
        let loc = self.ck.map_locs.get(&self.ck.key(e.id.0)).expect("checked dynamic literal").clone();
        let ls = self.location_value(&loc);
        let (esv, eav, nv) = (self.iconst(Ty::I64, es as u64), self.iconst(Ty::I64, ea as u64), self.iconst(Ty::I64, count));
        let (dp, lp) = (self.slot_addr(s), self.slot_addr(ls));
        self.runtime_call("__dynamic_array_reserve", vec![V::S(dp), V::S(esv), V::S(eav), V::S(nv), V::M(lp)]);
        let at = self.tt.array(count, elem);
        let items = self.temp(at);
        let asz = self.size(at);
        let ip = self.slot_addr(items);
        self.memzero(ip, asz);
        let il = self.local_of(ip);
        self.store_lit_elems(il, elem, placed);
        let (esv, eav, nv) = (self.iconst(Ty::I64, es as u64), self.iconst(Ty::I64, ea as u64), self.iconst(Ty::I64, count));
        let (dp, ip, lp) = (self.slot_addr(s), self.slot_addr(items), self.slot_addr(ls));
        self.runtime_call("__dynamic_array_append", vec![V::S(dp), V::S(esv), V::S(eav), V::S(ip), V::S(nv), V::M(lp)]);
        V::M(self.slot_addr(s))
    }

    /// `map[K]V{k = v, ...}` (M7, upstream `Type_Map`): `__dynamic_map_reserve` of twice the
    /// element count, then each pair set in order (a repeated key keeps the last value).
    fn map_literal(&mut self, e: &'a Expr, t: TypeId, elems: &'a [ExprId]) -> V {
        let (k, vt) = self.map_parts(t);
        let s = self.temp(t);
        let size = self.size(t);
        let p = self.slot_addr(s);
        self.memzero(p, size);
        let loc = self.ck.map_locs.get(&self.ck.key(e.id.0)).expect("checked dynamic literal").clone();
        let ls = self.location_value(&loc);
        let info = self.map_info(t);
        let n = self.iconst(Ty::I64, 2 * elems.len() as u64);
        let (mp, lp) = (self.slot_addr(s), self.slot_addr(ls));
        self.runtime_call("__dynamic_map_reserve", vec![V::S(mp), V::S(info), V::S(n), V::M(lp)]);
        for &el in elems {
            let ExprKind::FieldValue { field, value } = self.ex(el).kind else { unreachable!("checked map literal") };
            let kv = self.val_as(self.ex(field), k);
            let ks = self.temp(k);
            let kp = self.slot_addr(ks);
            self.store_mem(kp, k, kv);
            let v = self.val_as(self.ex(value), vt);
            let mp = self.slot_addr(s);
            let ml = self.local_of(mp);
            self.map_store(ml, ks, t, e.id.0, v);
        }
        V::M(self.slot_addr(s))
    }

    /// Is element `x` (of type `xt`) in the bit_set value `s` of type `st`?
    ///
    /// As upstream (`lb_build_binary_in`): the key `x - lower` is computed in the set's
    /// backing integer type (so it wraps there) and the stored bit at that index is read; a
    /// key of the backing width or more gives false. A set holding bits outside its declared
    /// range (through `transmute`) therefore answers `in` for them as upstream does (M7.5
    /// audit: Vili masked to the declared range).
    fn bit_set_has(&mut self, st: TypeId, s: ValueId, xt: TypeId, x: ValueId) -> ValueId {
        let Some(TypeKind::BitSet { lo, .. }) = self.base_kind(st) else { unreachable!() };
        let width = u64::from(self.size(st)) * 8;
        let sv = self.widen_i64(st, s);
        let xv = self.widen_i64(xt, x);
        let lov = self.iconst(Ty::I64, lo as u64);
        let mut k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: xv, b: lov }, Ty::I64);
        if width < 64 {
            let mask = self.iconst(Ty::I64, (1u64 << width) - 1);
            k = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: k, b: mask }, Ty::I64);
        }
        let span = self.iconst(Ty::I64, width - 1);
        let inr = self.b.ins(InstKind::Icmp { cc: IntCC::Ule, ty: Ty::I64, a: k, b: span }, Ty::I8);
        let sh = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: Ty::I64, a: sv, b: k }, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let bit = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: sh, b: one }, Ty::I64);
        let b8 = self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I8, a: bit }, Ty::I8);
        self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: b8, b: inr }, Ty::I8)
    }

    /// `x[lo:hi]` for arrays, slices, strings and multi-pointers.
    fn slice(&mut self, e: &'a Expr, x: &'a Expr, lo: Option<&'a Expr>, hi: Option<&'a Expr>) -> V {
        let t = self.ty(e);
        if self.soa_info(t).is_some() {
            return self.soa_slice(e, x, lo, hi);
        }
        let (base, len, elem) = self.seq(x);
        // Keep the base and length across the bound expressions (which may create blocks).
        let bl = self.local_of(base);
        let ll = len.map(|n| self.local_of(n));
        let lov = match lo {
            Some(b) => {
                let bt = self.ty(b);
                let v = self.expr(b);
                self.widen_i64(bt, v)
            }
            None => self.iconst(Ty::I64, 0),
        };
        let lol = self.local_of(lov);
        let es = self.size(elem);
        if hi.is_none() && ll.is_none() {
            // `p[lo:]` on a multi-pointer: a multi-pointer.
            let lov = self.local_get(lol, Ty::I64);
            let base = self.local_get(bl, Ty::Ptr);
            return V::S(self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(lov), scale: es, off: 0 }, Ty::Ptr));
        }
        let hiv = match hi {
            Some(b) => {
                let bt = self.ty(b);
                let v = self.expr(b);
                self.widen_i64(bt, v)
            }
            None => self.local_get(ll.unwrap(), Ty::I64),
        };
        let lov = self.local_get(lol, Ty::I64);
        let n = match ll {
            Some(l) => self.local_get(l, Ty::I64),
            // A multi-pointer: only lo <= hi can be checked.
            None => hiv,
        };
        match self.ck.check_locs.get(&self.ck.key(e.id.0)).cloned() {
            _ if self.no_bc => {}
            Some(loc) => {
                // With the runtime: `runtime.*slice_expr_error*` reports and traps.
                let hl = self.local_of(hiv);
                let nl = self.local_of(n);
                // M5.5: the runtime procedure is called only when its own test fails (inlined
                // here: upstream `multi_pointer_slice_expr_error`, `slice_expr_error_lo_hi`,
                // `slice_expr_error_hi`).
                let (lo1, hi1, n1) = (self.local_get(lol, Ty::I64), self.local_get(hl, Ty::I64), self.local_get(nl, Ty::I64));
                let zero = self.iconst(Ty::I64, 0);
                let le = |s: &mut Self, a: ValueId, b: ValueId| s.b.ins(InstKind::Icmp { cc: IntCC::Sle, ty: Ty::I64, a, b }, Ty::I8);
                let and = |s: &mut Self, a: ValueId, b: ValueId| s.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a, b }, Ty::I8);
                let ok = if ll.is_none() {
                    le(self, lo1, hi1)
                } else if lo.is_some() {
                    let (a, b, c, d) = (le(self, zero, lo1), le(self, lo1, n1), le(self, lo1, hi1), le(self, hi1, n1));
                    let ab = and(self, a, b);
                    let cd = and(self, c, d);
                    and(self, ab, cd)
                } else {
                    let (a, b) = (le(self, zero, hi1), le(self, hi1, n1));
                    and(self, a, b)
                };
                let multi = ll.is_none();
                let has_lo = lo.is_some();
                self.unless(ok, |s| {
                    let (lo2, hi2, n2) = (s.local_get(lol, Ty::I64), s.local_get(hl, Ty::I64), s.local_get(nl, Ty::I64));
                    if multi {
                        s.runtime_check("multi_pointer_slice_expr_error", &loc, &[lo2, hi2]);
                    } else if has_lo {
                        s.runtime_check("slice_expr_error_lo_hi", &loc, &[lo2, hi2, n2]);
                    } else {
                        s.runtime_check("slice_expr_error_hi", &loc, &[hi2, n2]);
                    }
                });
                let _ = (lov, hiv);
                return self.slice_value(t, bl, lol, hl, es);
            }
            None => self.b.ins_void(InstKind::SliceCheck { lo: lov, hi: hiv, len: n }),
        }
        let base = self.local_get(bl, Ty::Ptr);
        let d = self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(lov), scale: es, off: 0 }, Ty::Ptr);
        let n = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: hiv, b: lov }, Ty::I64);
        let r = self.temp(t);
        let rp = self.slot_addr(r);
        self.store_at(Ty::Ptr, rp, 0, d);
        self.store_at(Ty::I64, rp, 8, n);
        V::M(rp)
    }

    /// The slice `base[lo:hi]` from locals (after a runtime check, which is a call).
    fn slice_value(&mut self, t: TypeId, bl: LocalId, lol: LocalId, hl: LocalId, es: u32) -> V {
        let base = self.local_get(bl, Ty::Ptr);
        let lov = self.local_get(lol, Ty::I64);
        let hiv = self.local_get(hl, Ty::I64);
        let d = self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(lov), scale: es, off: 0 }, Ty::Ptr);
        let n = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: hiv, b: lov }, Ty::I64);
        let r = self.temp(t);
        let rp = self.slot_addr(r);
        self.store_at(Ty::Ptr, rp, 0, d);
        self.store_at(Ty::I64, rp, 8, n);
        V::M(rp)
    }

    /// Runs `fail` (a runtime check that reports and traps) only when `ok` (an `I8` boolean)
    /// is false: `if !ok { fail }`, where `fail` calls a runtime check procedure only when its own
    /// test fails, so that call never returns: the failure block ends in `unreachable`
    /// (M6; the native backend treats such a call as cold). This holds because index and
    /// slice checks are emitted only while `ODIN_NO_BOUNDS_CHECK` is false (M6.5: under
    /// `-no-bounds-check` there are none), so the `@(disabled=ODIN_NO_BOUNDS_CHECK)`
    /// procedures called here are enabled, and each reports and traps (or calls the
    /// context's `assertion_failure_proc`, which is `-> !`).
    fn unless(&mut self, ok: ValueId, fail: impl FnOnce(&mut Self)) {
        let (fail_b, cont) = (self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond: ok, then_: cont, else_: fail_b });
        self.b.switch_to(fail_b);
        fail(self);
        if self.b.is_open() {
            self.b.terminate(Term::Unreachable);
        }
        self.b.switch_to(cont);
    }

    /// Call the runtime check `base` (`_with_context` when this procedure has a context,
    /// else `_contextless`, as upstream) with the position and the `int` operands.
    fn runtime_check(&mut self, base: &str, loc: &(std::rc::Rc<str>, i32, i32), ints: &[ValueId]) {
        let name = if self.ctx.is_some() { format!("{base}_with_context") } else { format!("{base}_contextless") };
        let pid = *self.ck.runtime_procs.get(name.as_str()).expect("runtime check procedure");
        let d = self.str_data(loc.0.as_bytes());
        let n = self.iconst(Ty::I64, loc.0.len() as u64);
        let file = self.make_string(d, n);
        let line = self.iconst(Ty::I32, loc.1 as u32 as u64);
        let col = self.iconst(Ty::I32, loc.2 as u32 as u64);
        let mut vals = vec![file, V::S(line), V::S(col)];
        vals.extend(ints.iter().map(|&v| V::S(v)));
        let tys = self.ck.procs[pid].params.clone();
        self.call_with(CallKind::Direct(pid), vals, tys);
    }

    /// A runtime check taking `ok` before the location (`type_assertion_check2_*`), then
    /// `rest`.
    fn runtime_check_ok(&mut self, base: &str, ok: ValueId, loc: &(std::rc::Rc<str>, i32, i32), rest: &[(V, TypeId)]) {
        let name = if self.ctx.is_some() { format!("{base}_with_context") } else { format!("{base}_contextless") };
        let pid = *self.ck.runtime_procs.get(name.as_str()).expect("runtime check procedure");
        let d = self.str_data(loc.0.as_bytes());
        let n = self.iconst(Ty::I64, loc.0.len() as u64);
        let file = self.make_string(d, n);
        let line = self.iconst(Ty::I32, loc.1 as u32 as u64);
        let col = self.iconst(Ty::I32, loc.2 as u32 as u64);
        let mut vals = vec![V::S(ok), file, V::S(line), V::S(col)];
        vals.extend(rest.iter().map(|&(v, _)| v));
        let tys = self.ck.procs[pid].params.clone();
        self.call_with(CallKind::Direct(pid), vals, tys);
    }

    fn builtin(&mut self, b: Builtin, args: Vec<&'a Expr>) -> V {
        match b {
            Builtin::Intr(_) => unreachable!("intrinsics are lowered by `intrinsic`"),
            Builtin::Len | Builtin::Cap => {
                let x = args[0];
                let xt = self.ty(x);
                let v = self.val(x);
                // Upstream `len`/`cap` look through one pointer.
                let (p, xt) = match self.base_kind(xt) {
                    Some(TypeKind::Pointer(inner)) => (Self::scalar(v), inner),
                    _ => (self.mem_of(v, xt), xt),
                };
                if xt.core() == Core::Map {
                    return V::S(self.map_len_cap(p, b == Builtin::Cap));
                }
                if matches!(xt.core(), Core::Cstring | Core::Cstring16) {
                    let s = if matches!(self.base_kind(self.ty(x)), Some(TypeKind::Pointer(_))) { self.load(Ty::Ptr, p, 0) } else { Self::scalar(v) };
                    let f = if xt.core() == Core::Cstring { "cstring_len" } else { "cstring16_len" };
                    return self.runtime_call(f, vec![V::S(s)])[0].0;
                }
                // An `#soa` slice or dynamic array (M7): its `__$len` and `__$cap` fields.
                if self.soa_info(xt).is_some() {
                    return V::S(if b == Builtin::Cap { self.soa_cap(xt, p) } else { self.soa_len(xt, p) });
                }
                // `[dynamic; N]T` (M7): `len` after the inline data (`cap` is a constant).
                if let Some(TypeKind::FixedDynArray { cap, elem }) = self.base_kind(xt) {
                    let lo = self.fixed_len_at(cap, elem) as u32;
                    return V::S(self.load(Ty::I64, p, lo));
                }
                // `Raw_Dynamic_Array{data, len, cap, allocator}`; a slice's capacity is its length.
                let off = if b == Builtin::Cap && xt.core() == Core::DynArray { 16 } else { 8 };
                V::S(self.load(Ty::I64, p, off))
            }
            Builtin::Card if self.agg(self.ty(args[0])) => {
                let xt = self.ty(args[0]);
                let v = self.val(args[0]);
                V::S(self.wbs_card(xt, v))
            }
            Builtin::Card => {
                let x = args[0];
                let xt = self.ty(x);
                let v = self.expr(x);
                let v = self.widen_i64(xt, v);
                V::S(self.popcount(v))
            }
            Builtin::RawData => {
                let x = args[0];
                let xt = self.ty(x);
                let v = self.val(x);
                if matches!(self.base_kind(xt), Some(TypeKind::Pointer(_))) {
                    return v;
                }
                let p = self.mem_of(v, xt);
                V::S(self.load(Ty::Ptr, p, 0))
            }
            // 128-bit operands (M7, core:net): each copied to a slot, the result chosen in
            // memory.
            Builtin::Min | Builtin::Max | Builtin::Clamp if is_wide(self.mt(self.ty(args[0]))) => {
                let t = self.mt(self.ty(args[0]));
                let tys = vec![t; args.len()];
                let vals = self.vals_list(&args, Some(&tys));
                let slots: Vec<SlotId> = vals
                    .into_iter()
                    .map(|v| {
                        let s = self.temp(t);
                        let (d, p) = (self.slot_addr(s), self.mem_of(v, t));
                        self.copy(d, p, 16);
                        s
                    })
                    .collect();
                let res = slots[0];
                let take = |s: &mut Self, from: SlotId, res_is_left: bool| {
                    let (r, f) = (s.slot_addr(res), s.slot_addr(from));
                    let (a, b) = if res_is_left { (r, f) } else { (f, r) };
                    let c = s.compare_v(BinaryOp::Lt, t, V::M(a), V::M(b));
                    let (tb, done) = (s.b.new_block(), s.b.new_block());
                    s.b.terminate(Term::Br { cond: c, then_: tb, else_: done });
                    s.b.switch_to(tb);
                    let (r, f) = (s.slot_addr(res), s.slot_addr(from));
                    s.copy(r, f, 16);
                    s.jump(done);
                    s.b.switch_to(done);
                };
                match b {
                    // `min`: take `v` when v < res; `max`: when res < v.
                    Builtin::Min | Builtin::Max => {
                        for &sl in &slots[1..] {
                            take(self, sl, b == Builtin::Max);
                        }
                    }
                    // `clamp(x, lo, hi)`: lo when x < lo, then hi when hi < x.
                    _ => {
                        take(self, slots[1], true);
                        take(self, slots[2], false);
                    }
                }
                V::M(self.slot_addr(res))
            }
            Builtin::Min | Builtin::Max => {
                let t = self.ty(args[0]);
                let t = self.mt(t);
                // Left to right, held across operands that create blocks (M5.5).
                let tys = vec![t; args.len()];
                let vals: Vec<ValueId> = self.vals_list(&args, Some(&tys)).into_iter().map(Self::scalar).collect();
                // Endian-specific integers (M7) are compared natively.
                let et = t;
                let (t, vals) = if et.is_endian() {
                    (et.native(), vals.into_iter().map(|v| Self::scalar(self.endian_to_native(et, V::S(v)))).collect())
                } else {
                    (t, vals)
                };
                // Each `select` ends the block: later operands are read back from locals.
                let ty = self.sty(t);
                let locals: Vec<LocalId> = vals.iter().map(|&v| self.local_of(v)).collect();
                let mut best = self.local_get(locals[0], ty);
                for &l in &locals[1..] {
                    let v = self.local_get(l, ty);
                    // `min`: take `v` when v < best; `max`: when best < v.
                    let take = if b == Builtin::Min { self.less(t, v, best) } else { self.less(t, best, v) };
                    best = self.select(take, v, best, ty);
                }
                if et.is_endian() { self.native_to_endian(et, V::S(best)) } else { V::S(best) }
            }
            Builtin::Clamp => {
                let t = self.ty(args[0]);
                let t = self.mt(t);
                let tys = vec![t; args.len()];
                let v: Vec<ValueId> = self.vals_list(&args, Some(&tys)).into_iter().map(Self::scalar).collect();
                let et = t;
                let (t, v) = if et.is_endian() {
                    (et.native(), v.into_iter().map(|x| Self::scalar(self.endian_to_native(et, V::S(x)))).collect::<Vec<_>>())
                } else {
                    (t, v)
                };
                let ty = self.sty(t);
                let hi = self.local_of(v[2]);
                let lt_lo = self.less(t, v[0], v[1]);
                let x = self.select(lt_lo, v[1], v[0], ty);
                let h = self.local_get(hi, ty);
                let gt_hi = self.less(t, h, x);
                let r = self.select(gt_hi, h, x, ty);
                if et.is_endian() { self.native_to_endian(et, V::S(r)) } else { V::S(r) }
            }
            // Complex and quaternion magnitudes (M7): the runtime procedure upstream calls.
            Builtin::Abs if self.ty(args[0]).is_complex_like() => {
                let (name, _) = self.ty(args[0]).abs_runtime_proc().expect("a complex or quaternion type");
                let v = self.val(args[0]);
                self.runtime_call(name, vec![v]).into_iter().next().expect("one result").0
            }
            Builtin::Abs if is_wide(self.mt(self.ty(args[0]))) => {
                // 128-bit (M5): with m = x >> 127 (arithmetic), (x ~ m) - m.
                let t = self.mt(self.ty(args[0]));
                let x = self.val_as(args[0], t);
                if t.is_unsigned_int() {
                    return x;
                }
                let (lo, hi) = self.halves(x);
                let s63 = self.iconst(Ty::I64, 63);
                let m = self.b.ins(InstKind::Bin { op: BinOp::AShr, ty: Ty::I64, a: hi, b: s63 }, Ty::I64);
                let xl = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I64, a: lo, b: m }, Ty::I64);
                let xh = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I64, a: hi, b: m }, Ty::I64);
                let xv = self.wide(xl, xh);
                let mv = self.wide(m, m);
                self.wide_arith(BinaryOp::Sub, t, t, xv, mv)
            }
            Builtin::Abs => {
                let t = self.ty(args[0]);
                let t = self.mt(t);
                let x = self.val_as(args[0], t);
                let x = Self::scalar(x);
                let ty = self.sty(t);
                if t.is_float() {
                    // The sign bit cleared, as upstream (M7: `x < 0 ? -x : x` kept the sign of
                    // -0.0 and of a negative NaN).
                    let ity = if ty == Ty::F32 { Ty::I32 } else { Ty::I64 };
                    let bits = self.bits_as(ty, ity, x);
                    let m = self.iconst(ity, if ity == Ty::I32 { 0x7fff_ffff } else { 0x7fff_ffff_ffff_ffff });
                    let a = self.b.ins(InstKind::Bin { op: BinOp::And, ty: ity, a: bits, b: m }, ity);
                    V::S(self.bits_as(ity, ty, a))
                } else if t.is_unsigned_int() {
                    V::S(x)
                } else {
                    let z = self.iconst(ty, 0);
                    let neg = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty, a: x, b: z }, Ty::I8);
                    let n = self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: x }, ty);
                    V::S(self.select(neg, n, x, ty))
                }
            }
            Builtin::Complex | Builtin::Quaternion => unreachable!("lowered by `complex_value`"),
            Builtin::SoaZip | Builtin::SoaUnzip => unreachable!("lowered in `lower/soa.rs`"),
            Builtin::Component(k) => {
                let t = self.ty(args[0]);
                let v = self.val(args[0]);
                self.component(t, v, k as u32)
            }
            Builtin::Swizzle => unreachable!("lowered by `swizzle_call`"),
            Builtin::ExpandValues => unreachable!("lowered by `expand_values`"),
            // `conj` (M7): a copy with the imaginary parts' sign bits flipped (exactly a
            // float negation, for every component width).
            Builtin::Conj => {
                let t = self.ty(args[0]);
                let v = self.val(args[0]);
                let src = self.mem_of(v, t);
                let s = self.temp(t);
                let size = self.size(t);
                let d = self.slot_addr(s);
                self.copy(d, src, size);
                let (cw, imag): (u32, &[u32]) = match t.native().core() {
                    Core::Complex(b) => (b as u32 / 16, &[1]),
                    Core::Quaternion(b) => (b as u32 / 32, &[0, 1, 2]),
                    _ => unreachable!("checked conj operand"),
                };
                let ity = match cw {
                    2 => Ty::I16,
                    4 => Ty::I32,
                    _ => Ty::I64,
                };
                for &k in imag {
                    let d = self.slot_addr(s);
                    let x = self.load(ity, d, k * cw);
                    let m = self.iconst(ity, 1u64 << (cw * 8 - 1));
                    let y = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: ity, a: x, b: m }, ity);
                    self.store_at(ity, d, k * cw, y);
                }
                V::M(self.slot_addr(s))
            }
            Builtin::SizeOf | Builtin::AlignOf | Builtin::OffsetOf | Builtin::OffsetOfByString | Builtin::TypeOf | Builtin::TypeidOf => {
                unreachable!("folded by the checker")
            }
            Builtin::TypeInfoOf => unreachable!("lowered by `type_info_of`"),
        }
    }

    /// `a < b` for two scalars of the ordered type `t` (an `I8` truth value).
    fn less(&mut self, t: TypeId, a: ValueId, b: ValueId) -> ValueId {
        let ty = self.sty(t);
        if t.is_float() {
            self.b.ins(InstKind::Fcmp { cc: FloatCC::Lt, ty, a, b }, Ty::I8)
        } else {
            let cc = if t.signed() { IntCC::Slt } else { IntCC::Ult };
            self.b.ins(InstKind::Icmp { cc, ty, a, b }, Ty::I8)
        }
    }

    /// `cond ? a : b` for scalars (through a local, as the ternary operator).
    pub(super) fn select(&mut self, cond: ValueId, a: ValueId, b: ValueId, ty: Ty) -> ValueId {
        // OIR values are block-local: both operands go through locals.
        let res = self.b.new_local(ty);
        let la = self.b.new_local(ty);
        self.b.ins_void(InstKind::LocalSet(la, a));
        self.b.ins_void(InstKind::LocalSet(res, b));
        let (tb, done) = (self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond, then_: tb, else_: done });
        self.b.switch_to(tb);
        let av = self.local_get(la, ty);
        self.b.ins_void(InstKind::LocalSet(res, av));
        self.jump(done);
        self.b.switch_to(done);
        self.local_get(res, ty)
    }

    /// Population count of an `I64` (SWAR).
    fn popcount(&mut self, x: ValueId) -> ValueId {
        let c = |s: &mut Self, v: u64| s.iconst(Ty::I64, v);
        let bin = |s: &mut Self, op: BinOp, a: ValueId, b: ValueId| s.b.ins(InstKind::Bin { op, ty: Ty::I64, a, b }, Ty::I64);
        let one = c(self, 1);
        let m1 = c(self, 0x5555_5555_5555_5555);
        let t = bin(self, BinOp::LShr, x, one);
        let t = bin(self, BinOp::And, t, m1);
        let x = bin(self, BinOp::Sub, x, t);
        let two = c(self, 2);
        let m2 = c(self, 0x3333_3333_3333_3333);
        let a = bin(self, BinOp::And, x, m2);
        let t = bin(self, BinOp::LShr, x, two);
        let t = bin(self, BinOp::And, t, m2);
        let x = bin(self, BinOp::Add, a, t);
        let four = c(self, 4);
        let m4 = c(self, 0x0f0f_0f0f_0f0f_0f0f);
        let t = bin(self, BinOp::LShr, x, four);
        let x = bin(self, BinOp::Add, x, t);
        let x = bin(self, BinOp::And, x, m4);
        let h = c(self, 0x0101_0101_0101_0101);
        let x = bin(self, BinOp::Mul, x, h);
        let s56 = c(self, 56);
        bin(self, BinOp::LShr, x, s56)
    }
}
