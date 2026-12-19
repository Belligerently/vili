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
use crate::check::{ArgSrc, Builtin, CallTarget, Cc, Checked, DeferKind, Selection, Storage, SymKind};
use crate::intern::FxHashMap;
use crate::intern::Sym;
use crate::types::{ConstVal, Core, IntTy, TypeId, TypeKind, TypeTable};
use oir::{
    AbiParam, AddrOf, BinOp, BlockId, CallConv, CastOp, DataId, ExternId, FloatCC, FuncBuilder, FuncId, GlobalId, InstKind, IntCC, Linkage, LocalId, Sig,
    SlotId, StaticId, Term, Ty, UnOp, ValueId,
};

mod call;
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
                Some(_) => guard::fail(
                    p.span.lo,
                    format!("foreign procedure '{}' is declared with different machine signatures; Vili does not support this yet", p.link_name),
                ),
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
                Some(ConstVal::Str(s)) if g.ty.core() == Core::String => {
                    let id = intern_str(&mut m, &mut strings, s);
                    st.init = vec![0; 16];
                    st.init[8..16].copy_from_slice(&(s.len() as u64).to_le_bytes());
                    st.relocs.push((0, AddrOf::Data(id, 0)));
                }
                // `string16`/`cstring16` (M5): UTF-16 data.
                Some(ConstVal::Str(s)) if matches!(g.ty.core(), Core::String16 | Core::Cstring16) => {
                    let id = intern_str16(&mut m, &mut strings, s);
                    st.init = vec![0; if g.ty.core() == Core::String16 { 16 } else { 8 }];
                    if g.ty.core() == Core::String16 {
                        st.init[8..16].copy_from_slice(&(utf16_units(s).len() as u64).to_le_bytes());
                    }
                    st.relocs.push((0, AddrOf::Data(id, 0)));
                }
                Some(ConstVal::Str(s)) => {
                    let id = intern_str(&mut m, &mut strings, s);
                    st.init = vec![0; 8];
                    st.relocs.push((0, AddrOf::Data(id, 0)));
                }
                Some(v) => {
                    let ty = abi::scalar_ty(tt, g.ty);
                    st.init = const_bits_of(g.ty, ty, v).to_le_bytes()[..ty.bytes() as usize].to_vec();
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
    for (pid, p) in ck.procs.iter().enumerate() {
        if p.foreign && is_runtime_synth(&p.link_name) {
            // Declared by the runtime, defined by the compiler (upstream
            // `lb_create_startup_runtime`/`lb_create_cleanup_runtime`): global
            // initialization in `Checked::global_init_order`, then the `@(init)` procedures;
            // the cleanup calls the `@(fini)` procedures.
            ck.inst.set(0);
            let lowered = p.abi.clone().expect("lowered signature");
            let b = FuncBuilder::new(p.link_name.clone(), lowered.sig.clone(), Linkage::Local);
            let mut l = Lower {
                f: file,
                ck,
                tt: &mut *tt,
                m: &mut m,
                callees: &callees,
                strings: &mut strings,
                helpers: &mut helpers,
                globals: &globals,
                nfuncs,
                b,
                vars: FxHashMap::default(),
                targets: Vec::new(),
                defers: Vec::new(),
                ctx: None,
                ctx_stack: Vec::new(),
                ctx_owned: None,
                pid,
                lowered,
                no_bc: false,
            };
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
        let lit = ck.proc_lit(file, pid).expect("procedure literal");
        ck.inst.set(p.inst);
        let linkage = if p.export { Linkage::Export } else { Linkage::Local };
        let lowered = p.abi.clone().expect("lowered signature");
        let b = FuncBuilder::new_with(p.link_name.clone(), lowered.sig.clone(), linkage, std::mem::take(&mut store));
        let mut l = Lower {
            f: file,
            ck,
            tt: &mut *tt,
            m: &mut m,
            callees: &callees,
            strings: &mut strings,
            helpers: &mut helpers,
            globals: &globals,
            nfuncs,
            b,
            vars: FxHashMap::default(),
            targets: Vec::new(),
            defers: Vec::new(),
            ctx: None,
            ctx_stack: Vec::new(),
            ctx_owned: None,
            pid,
            lowered,
            no_bc: false,
        };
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
        let mut l = Lower {
            f: file,
            ck,
            tt: &mut *tt,
            m: &mut m,
            callees: &callees,
            strings: &mut strings,
            helpers: &mut helpers,
            globals: &globals,
            nfuncs,
            b,
            vars: FxHashMap::default(),
            targets: Vec::new(),
            defers: Vec::new(),
            ctx: None,
            ctx_stack: Vec::new(),
            ctx_owned: None,
            pid: ck.main_proc,
            lowered,
            no_bc: false,
        };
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
        let mut l = Lower {
            f: file,
            ck,
            tt: &mut *tt,
            m: &mut m,
            callees: &callees,
            strings: &mut strings,
            helpers: &mut helpers,
            globals: &globals,
            nfuncs,
            b,
            vars: FxHashMap::default(),
            targets: Vec::new(),
            defers: Vec::new(),
            ctx: None,
            ctx_stack: Vec::new(),
            ctx_owned: None,
            pid: ck.main_proc,
            lowered,
            no_bc: false,
        };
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
                let mut l = Lower {
                    f: file,
                    ck,
                    tt: &mut *tt,
                    m: &mut m,
                    callees: &callees,
                    strings: &mut strings,
                    helpers: &mut helpers,
                    globals: &globals,
                    nfuncs,
                    b,
                    vars: FxHashMap::default(),
                    targets: Vec::new(),
                    defers: Vec::new(),
                    ctx: None,
                    ctx_stack: Vec::new(),
                    ctx_owned: None,
                    pid: ck.main_proc,
                    lowered,
                    no_bc: false,
                };
                l.key_helper(h);
                l.b.finish()
            }
        };
        m.funcs.push(f);
        k += 1;
    }
    m
}

/// Runtime procedures the compiler defines (declared `foreign` by `base:runtime`).
fn is_runtime_synth(link_name: &str) -> bool {
    matches!(link_name, "__$startup_runtime" | "__$cleanup_runtime")
}

/// The UTF-16 code units of a constant's (UTF-8) text, as upstream's `string_to_string16`.
pub(crate) fn utf16_units(s: &[u8]) -> Vec<u16> {
    String::from_utf8_lossy(s).encode_utf16().collect()
}

/// A `string16`/`cstring16` constant's data: its UTF-16 code units, little-endian, with a
/// terminating 0 unit (M5).
fn intern_str16(m: &mut oir::Module, strings: &mut FxHashMap<Vec<u8>, DataId>, s: &[u8]) -> DataId {
    let mut bytes: Vec<u8> = utf16_units(s).iter().flat_map(|u| u.to_le_bytes()).collect();
    bytes.push(0); // `intern_str` adds the second byte of the terminator.
    intern_str(m, strings, &bytes)
}

fn intern_str(m: &mut oir::Module, strings: &mut FxHashMap<Vec<u8>, DataId>, s: &[u8]) -> DataId {
    let mut bytes = s.to_vec();
    bytes.push(0);
    let next = strings.len();
    let id = *strings.entry(bytes.clone()).or_insert_with(|| DataId(next as u32));
    if id.index() == m.data.len() {
        m.data.push(oir::Data { name: format!("main.$str{}", id.0), bytes });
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

/// What runs when a scope closes.
#[derive(Clone, Debug)]
enum Deferred {
    /// A `defer` statement.
    Stmt(StmtId),
    /// A `deferred_*` procedure (M5) with the values it receives, kept in temporaries.
    Call(usize, Vec<(SlotId, TypeId)>),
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
            Core::Enum => match self.base_kind(t) {
                Some(TypeKind::Enum(e)) => e.base,
                _ => unreachable!(),
            },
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
        if ty.is_float() { self.b.ins(InstKind::Fconst { ty, value: 0.0 }, ty) } else { self.iconst(ty, 0) }
    }

    /// A fresh stack slot of `size` bytes, padded to a multiple of 8 so the ABI's
    /// register-sized parts can be read and written whole.
    fn raw_temp(&mut self, size: u32, align: u32) -> SlotId {
        self.b.new_slot(size.max(1).next_multiple_of(8), align.clamp(1, 16))
    }
    fn temp(&mut self, t: TypeId) -> SlotId {
        let (size, align) = (self.size(t), self.align(t));
        self.raw_temp(size, align)
    }
    fn slot_addr(&mut self, s: SlotId) -> ValueId {
        self.b.ins(InstKind::SlotAddr(s), Ty::Ptr)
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
                    let size = self.size(t);
                    self.copy(d, p, size);
                    Kept::Mem(s)
                }
            })
            .collect()
    }

    fn restore(&mut self, k: Kept) -> V {
        match k {
            Kept::Reg(l, ty) => V::S(self.local_get(l, ty)),
            Kept::Mem(s) => V::M(self.slot_addr(s)),
        }
    }

    // ------------------------------------------------------------- constants

    fn str_data(&mut self, s: &[u8]) -> ValueId {
        let id = intern_str(self.m, self.strings, s);
        self.b.ins(InstKind::DataAddr(id), Ty::Ptr)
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
            ConstVal::Int(i) if is_wide(t) => self.wide_const(i),
            ConstVal::Typeid(x) => {
                let id = self.tt.typeid_of(*x);
                V::S(self.iconst(Ty::I64, id))
            }
            ConstVal::Float(f) if is_wide(t) => self.wide_const(&f.as_integer().expect("integral constant")),
            ConstVal::Str(s) if t.core() == Core::String16 => {
                let id = intern_str16(self.m, self.strings, s);
                let data = self.b.ins(InstKind::DataAddr(id), Ty::Ptr);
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
            ConstVal::Str(s) => V::S(self.str_data(s)),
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

    fn var_of(&self, sid: usize) -> Var {
        match &self.ck.syms[sid].kind {
            SymKind::Var { storage: Storage::Global(g), .. } => self.globals[*g],
            _ => *self.vars.get(&sid).expect("variable declared before use"),
        }
    }

    fn var_addr(&mut self, v: Var) -> ValueId {
        match v {
            Var::Slot(s) => self.slot_addr(s),
            Var::Ind(l) => self.local_get(l, Ty::Ptr),
            Var::Static(s) => self.b.ins(InstKind::StaticAddr(s), Ty::Ptr),
            Var::Reg(_) | Var::Global(_) => unreachable!("scalar register variable has no address"),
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
            V::S(self.load(ty, a, 0))
        }
    }

    fn store_place(&mut self, p: Place, t: TypeId, v: V) {
        match p {
            Place::Discard => {}
            Place::Var(Var::Reg(l)) => self.b.ins_void(InstKind::LocalSet(l, Self::scalar(v))),
            Place::Var(Var::Global(g)) => self.b.ins_void(InstKind::GlobalSet(g, Self::scalar(v))),
            Place::Var(var) => {
                let a = self.var_addr(var);
                self.store_mem(a, t, v);
            }
            Place::Mem(a) => self.store_mem(a, t, v),
            Place::Map { mp, key, mt, at } => self.map_store(mp, key, mt, at, v),
            Place::Swizzle { base, elem, indices, count } => self.store_swizzle(base, elem, indices, count, t, v),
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
                self.copy(a, src, size);
            }
            V::S(x) => {
                let ty = self.sty(t);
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
            rsyms.iter().zip(&results).map(|(&s, &t)| self.load_place(Place::Var(self.var_of(s)), t)).collect()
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
        match e.kind {
            // A package member `pkg.name` is resolved like an identifier.
            ExprKind::Ident(_) | ExprKind::Selector { .. } if !matches!(e.kind, ExprKind::Selector { .. }) || self.ck.ident(e.id).is_some() => {
                let Some(sid) = self.ck.ident(e.id) else { return Place::Discard };
                match &self.ck.syms[sid].kind {
                    SymKind::Var { .. } => Place::Var(self.var_of(sid)),
                    _ => Place::Discard,
                }
            }
            ExprKind::Context => {
                let p = self.ctx_ptr();
                Place::Mem(p)
            }
            ExprKind::Deref(x) => Place::Mem(self.expr(self.ex(x))),
            ExprKind::Selector { x, .. } => {
                let x = self.ex(x);
                let sel = *self.ck.selections.get(&self.ck.key(e.id.0)).expect("checked selector");
                let deref = match sel {
                    Selection::Field { deref, .. }
                    | Selection::Builtin { deref, .. }
                    | Selection::UsingPtr { deref, .. }
                    | Selection::Swizzle { deref, .. } => deref,
                };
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
                };
                Place::Mem(self.ptr_add(base, off))
            }
            ExprKind::Index { x, i } => {
                let (x, i) = (self.ex(x), self.ex(i));
                if self.is_map_index(e) {
                    return self.map_place(e, x, i);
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
            Some(TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Array | Core::Slice | Core::DynArray | Core::EnumArray) => {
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
            ExprKind::Paren(x) | ExprKind::InlineCall { x, .. } | ExprKind::Unary { x, .. } | ExprKind::Cast { x, .. } | ExprKind::Transmute { x, .. } => {
                self.has_cf(self.ex(x))
            }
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
        let s = self.temp(to);
        let es = self.size(elem);
        let ev = self.coerce(v, from, elem);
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
        // Through a `using` field: its address (a pointer) or a copy of it (a struct).
        match (from.core(), to.core()) {
            // A struct to the type of a `using`/`#subtype` field of any type (M5.5: a pointer
            // field, `core:sync/chan`'s `#subtype impl: ^Raw_Chan`, was an internal error).
            (Core::Struct, _) => {
                if let Some(off) = self.tt.using_offset(from, to) {
                    let p = self.mem_of(v, from);
                    let src = self.ptr_add(p, off as u32);
                    if !self.agg(to) {
                        return self.load_mem(src, to);
                    }
                    let s = self.temp(to);
                    let d = self.slot_addr(s);
                    let size = self.size(to);
                    self.copy(d, src, size);
                    return V::M(d);
                }
            }
            (Core::Pointer, Core::Pointer) => {
                if let (Some(TypeKind::Pointer(a)), Some(TypeKind::Pointer(b))) = (self.base_kind(from), self.base_kind(to))
                    && let Some(off) = self.tt.using_offset(a, b)
                {
                    let p = Self::scalar(v);
                    return V::S(self.ptr_add(p, off as u32));
                }
                if let Some(TypeKind::Pointer(a)) = self.base_kind(from)
                    && let Some(off) = self.tt.using_offset(a, to)
                {
                    let p = Self::scalar(v);
                    let src = self.ptr_add(p, off as u32);
                    return self.load_mem(src, to);
                }
            }
            // A pointer to a struct to the type of a `using`/`#subtype` field (M5.5): the
            // field's value, loaded (or copied) through the pointer.
            (Core::Pointer, _) => {
                if let Some(TypeKind::Pointer(a)) = self.base_kind(from)
                    && let Some(off) = self.tt.using_offset(a, to)
                {
                    let p = Self::scalar(v);
                    let src = self.ptr_add(p, off as u32);
                    if !self.agg(to) {
                        return self.load_mem(src, to);
                    }
                    let s = self.temp(to);
                    let d = self.slot_addr(s);
                    let size = self.size(to);
                    self.copy(d, src, size);
                    return V::M(d);
                }
            }
            _ => {}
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
        Some(match e.kind {
            ExprKind::Paren(x) | ExprKind::InlineCall { x, .. } => return self.val_any(self.ex(x)),
            ExprKind::WhenTernary { .. } => return self.val_any(self.strip(e)),
            ExprKind::Proc(_) => V::S(self.proc_addr(self.ck.proc_lits[&self.ck.key(e.id.0)])),
            ExprKind::OrReturn(_) | ExprKind::OrBranch { .. } => return self.multi(e).into_iter().next().map(|v| v.0),
            ExprKind::Context => {
                let p = self.ctx_ptr();
                self.load_mem(p, t)
            }
            ExprKind::OrElse { x, y } => self.or_else(self.ex(x), self.ex(y), t),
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
                        return v.map(|v| if broadcast || subtype { self.coerce(v, xt, t) } else { v });
                    }
                    _ => {}
                }
                let p = Place::Var(self.var_of(sid));
                self.load_place(p, t)
            }
            ExprKind::Unary { op, x } if is_wide(t) => {
                let v = self.val(self.ex(x));
                self.wide_unary(op, v)
            }
            ExprKind::Unary { op, x } => {
                let v = self.expr(self.ex(x));
                let mt = self.mt(t);
                let ty = self.sty(t);
                V::S(match op {
                    UnaryOp::Pos => v,
                    UnaryOp::Neg if mt.is_float() => self.b.ins(InstKind::Un { op: UnOp::FNeg, ty, a: v }, ty),
                    UnaryOp::CDeref | UnaryOp::ExpandValues => unreachable!("rejected by the checker"),
                    UnaryOp::Neg => self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: v }, ty),
                    // `b8`..`b64` too (M5.5): compared in 8 bits, then given the type's width.
                    // By truthiness: a payload other than 0 or 1 (a transmute) is true, so its
                    // negation is `false` (M5.5: tests/issues/test_issue_bool_comparison_truthiness).
                    UnaryOp::Not | UnaryOp::BitNot if mt.is_boolean() => {
                        let z = self.iconst(ty, 0);
                        let n = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: v, b: z }, Ty::I8);
                        self.bool_width(n, Ty::I8, ty)
                    }
                    UnaryOp::BitNot if t.core() == Core::BitSet => {
                        // The complement within the set's range.
                        let Some(TypeKind::BitSet { lo, hi, .. }) = self.base_kind(t) else { unreachable!() };
                        let bits = (hi - lo + 1) as u32;
                        let full = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
                        let m = self.iconst(ty, full);
                        self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a: v, b: m }, ty)
                    }
                    UnaryOp::BitNot => self.b.ins(InstKind::Un { op: UnOp::Not, ty, a: v }, ty),
                    UnaryOp::Not => unreachable!("checked"),
                })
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
            ExprKind::Binary { op, l, r, .. } => {
                let (l, r) = (self.ex(l), self.ex(r));
                let lt = self.ty(l);
                let rt = self.ty(r);
                if op.is_comparison() {
                    // A variant compared with its union converts to the union (M5).
                    let ot = if lt.is_untyped() || (rt.core() == Core::Union && lt.core() != Core::Union) { rt } else { lt };
                    let mixed_union =
                        ot.core() == Core::Union && (lt.core() != Core::Union || rt.core() != Core::Union) && !lt.is_untyped() && !rt.is_untyped();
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
                } else if t.is_endian() && !matches!(op, BinaryOp::Shl | BinaryOp::Shr) {
                    let ab = self.vals_list(&[l, r], None);
                    self.endian_arith(op, t, ab[0], ab[1])
                } else if matches!(op, BinaryOp::Shl | BinaryOp::Shr) && (t.is_endian() || rt.is_endian()) {
                    let ab = self.vals_list(&[l, r], None);
                    self.endian_shift(op, t, rt, ab[0], ab[1])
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
            ExprKind::Cast { x, .. } => self.conversion(self.ex(x), t),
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
                } else if let ExprKind::TypeAssert { x: u, .. } | ExprKind::MaybeUnwrap(u) = xi.kind {
                    // `&u.(T)` (M5.5): the checked data pointer, into the union itself.
                    let t = self.ty(xi);
                    V::S(self.checked_assert(e, self.ex(u), t, true))
                } else {
                    match self.place(x) {
                        Place::Mem(p) => V::S(p),
                        Place::Var(var) => V::S(self.var_addr(var)),
                        Place::Discard | Place::Map { .. } | Place::Swizzle { .. } => unreachable!("checked: addressable"),
                    }
                }
            }
            ExprKind::Deref(_) | ExprKind::Selector { .. } | ExprKind::Index { .. } => {
                let p = self.place(e);
                self.load_place(p, t)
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
            match self.place(x) {
                Place::Mem(p) => p,
                Place::Var(var) => self.var_addr(var),
                Place::Discard | Place::Map { .. } | Place::Swizzle { .. } => unreachable!("an addressable union"),
            }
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
        let ok = self.has_variant(xt, p, t);
        let from = self.tt.typeid_of(xt);
        let from = self.iconst(Ty::I64, from);
        (ok, p, from)
    }

    /// The several values of a multi-value expression (a call with several results, or
    /// the two-value type assertion).
    fn multi(&mut self, e: &'a Expr) -> Vec<(V, TypeId)> {
        let inner = self.strip(e);
        match inner.kind {
            ExprKind::OrReturn(x) => return self.or_return(self.ex(x)),
            ExprKind::OrBranch { x, is_continue, label } => return self.or_branch(self.ex(x), is_continue, label),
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
        if let Some(TypeKind::Array { len, elem }) = self.base_kind(to)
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
        let v = self.val(x);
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
            Some(TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } | TypeKind::EnumArray { elem, .. }) => {
                let s = self.temp(t);
                let size = self.size(t);
                let p = self.slot_addr(s);
                self.memzero(p, size);
                let es = self.size(elem);
                for (k, &el) in elems.iter().enumerate() {
                    let (idx, ve) = match self.ex(el).kind {
                        ExprKind::FieldValue { value, .. } => (*self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked index") as usize, self.ex(value)),
                        _ => (k, self.ex(el)),
                    };
                    // A ranged element (`lo..=hi = v`) evaluates its value once.
                    let n = self.ck.field_ranges.get(&self.ck.key(el.0)).copied().unwrap_or(1);
                    let v = self.val_as(ve, elem);
                    for j in 0..n {
                        let p = self.slot_addr(s);
                        let dst = self.ptr_add(p, (idx as u32 + j) * es);
                        self.store_mem(dst, elem, v);
                    }
                }
                V::M(self.slot_addr(s))
            }
            Some(TypeKind::Slice(elem)) => {
                let n = elems.len() as u64;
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
                let es = self.size(elem);
                for (k, &el) in elems.iter().enumerate() {
                    let v = self.val_as(self.ex(el), elem);
                    let p = addr(self);
                    let dst = self.ptr_add(p, k as u32 * es);
                    self.store_mem(dst, elem, v);
                }
                let r = self.temp(t);
                let rp = self.slot_addr(r);
                let d = addr(self);
                let nv = self.iconst(Ty::I64, n);
                self.store_at(Ty::Ptr, rp, 0, d);
                self.store_at(Ty::I64, rp, 8, nv);
                V::M(rp)
            }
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
            _ => unreachable!("checked compound literal"),
        }
    }

    /// Is element `x` (of type `xt`) in the bit_set value `s` of type `st`?
    fn bit_set_has(&mut self, st: TypeId, s: ValueId, xt: TypeId, x: ValueId) -> ValueId {
        let Some(TypeKind::BitSet { lo, hi, .. }) = self.base_kind(st) else { unreachable!() };
        let sv = self.widen_i64(st, s);
        let xv = self.widen_i64(xt, x);
        let lov = self.iconst(Ty::I64, lo as u64);
        let k = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: xv, b: lov }, Ty::I64);
        let span = self.iconst(Ty::I64, (hi - lo) as u64);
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
                // `Raw_Dynamic_Array{data, len, cap, allocator}`; a slice's capacity is its length.
                let off = if b == Builtin::Cap && xt.core() == Core::DynArray { 16 } else { 8 };
                V::S(self.load(Ty::I64, p, off))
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
            Builtin::Min | Builtin::Max => {
                let t = self.ty(args[0]);
                let t = self.mt(t);
                // Left to right, held across operands that create blocks (M5.5).
                let tys = vec![t; args.len()];
                let vals: Vec<ValueId> = self.vals_list(&args, Some(&tys)).into_iter().map(Self::scalar).collect();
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
                V::S(best)
            }
            Builtin::Clamp => {
                let t = self.ty(args[0]);
                let t = self.mt(t);
                let tys = vec![t; args.len()];
                let v: Vec<ValueId> = self.vals_list(&args, Some(&tys)).into_iter().map(Self::scalar).collect();
                let ty = self.sty(t);
                let hi = self.local_of(v[2]);
                let lt_lo = self.less(t, v[0], v[1]);
                let x = self.select(lt_lo, v[1], v[0], ty);
                let h = self.local_get(hi, ty);
                let gt_hi = self.less(t, h, x);
                V::S(self.select(gt_hi, h, x, ty))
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
                    let z = self.b.ins(InstKind::Fconst { ty, value: 0.0 }, ty);
                    let neg = self.b.ins(InstKind::Fcmp { cc: FloatCC::Lt, ty, a: x, b: z }, Ty::I8);
                    let n = self.b.ins(InstKind::Un { op: UnOp::FNeg, ty, a: x }, ty);
                    V::S(self.select(neg, n, x, ty))
                } else if t.is_unsigned_int() {
                    V::S(x)
                } else {
                    let z = self.iconst(ty, 0);
                    let neg = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty, a: x, b: z }, Ty::I8);
                    let n = self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: x }, ty);
                    V::S(self.select(neg, n, x, ty))
                }
            }
            Builtin::Component(k) => {
                let t = self.ty(args[0]);
                let v = self.val(args[0]);
                self.component(t, v, k as u32)
            }
            Builtin::SizeOf | Builtin::AlignOf | Builtin::OffsetOf | Builtin::TypeOf | Builtin::TypeidOf => unreachable!("folded by the checker"),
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
    fn select(&mut self, cond: ValueId, a: ValueId, b: ValueId, ty: Ty) -> ValueId {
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
