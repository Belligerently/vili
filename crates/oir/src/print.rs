//! Deterministic textual form of OIR and stable content fingerprints.
//!
//! The printed form depends only on the module's contents (never on addresses,
//! hash-map order or timing), so it is suitable for snapshot tests and, later, as
//! the input to per-function / per-package cache keys.

use crate::*;
use std::fmt::Write;

fn sig_str(sig: &Sig) -> String {
    let mut s = String::from("(");
    for (i, p) in sig.params.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&abi_str(p));
    }
    s.push(')');
    if sig.sret {
        s.push_str(" sret");
    }
    if let Some(r) = &sig.ret {
        let _ = write!(s, " -> {}", abi_str(r));
        for r in &sig.rets {
            let _ = write!(s, ", {}", abi_str(r));
        }
    }
    let _ = write!(s, " {}", if sig.cc == CallConv::Odin { "odin" } else { "c" });
    s
}

fn abi_str(p: &AbiParam) -> String {
    match p.ext {
        Ext::None => p.ty.name().to_string(),
        Ext::Sext => format!("{} sext", p.ty.name()),
        Ext::Zext => format!("{} zext", p.ty.name()),
    }
}

fn args_str(args: &[ValueId]) -> String {
    args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")
}

fn stname(m: &Module, st: StaticId) -> &str {
    m.statics.get(st.index()).map(|x| x.name.as_str()).unwrap_or("?")
}

fn off_str(off: i32) -> String {
    if off == 0 { String::new() } else { format!(" {off:+}") }
}

fn gname(m: &Module, g: GlobalId) -> &str {
    m.globals.get(g.index()).map(|g| g.name.as_str()).unwrap_or("?")
}

/// Instructions refer to other module items by symbol name, never by numeric id, so a
/// function's text does not change when unrelated items are added or reordered.
pub fn inst_str(m: &Module, f: &Func, inst: &Inst) -> String {
    let mut s = String::new();
    if let Some(r) = inst.result {
        let _ = write!(s, "{r}:{} = ", f.value_types[r.index()].name());
    }
    match &inst.kind {
        InstKind::Iconst { ty, imm } => {
            let _ = write!(s, "iconst.{} {:#x}", ty.name(), imm);
        }
        InstKind::Fconst { ty, value } => {
            let _ = write!(s, "fconst.{} {:#018x}", ty.name(), value.to_bits());
        }
        InstKind::LocalGet(l) => {
            let _ = write!(s, "local.get {l}");
        }
        InstKind::LocalSet(l, v) => {
            let _ = write!(s, "local.set {l}, {v}");
        }
        InstKind::GlobalGet(g) => {
            let _ = write!(s, "global.get @{}", gname(m, *g));
        }
        InstKind::GlobalSet(g, v) => {
            let _ = write!(s, "global.set @{}, {v}", gname(m, *g));
        }
        InstKind::DataAddr(d) => {
            let name = m.data.get(d.index()).map(|d| d.name.as_str()).unwrap_or("?");
            let _ = write!(s, "data.addr @{name}");
        }
        InstKind::Bin { op, ty, a, b } => {
            let _ = write!(s, "{}.{} {a}, {b}", op.name(), ty.name());
        }
        InstKind::Un { op, ty, a } => {
            let _ = write!(s, "{:?}.{} {a}", op, ty.name());
        }
        InstKind::Icmp { cc, ty, a, b } => {
            let _ = write!(s, "icmp.{:?}.{} {a}, {b}", cc, ty.name());
        }
        InstKind::Fcmp { cc, ty, a, b } => {
            let _ = write!(s, "fcmp.{:?}.{} {a}, {b}", cc, ty.name());
        }
        InstKind::Cast { op, from, to, a } => {
            let _ = write!(s, "{:?}.{}.{} {a}", op, from.name(), to.name());
        }
        InstKind::Call { func, args } => {
            let name = m.funcs.get(func.index()).map(|f| f.name.as_str()).unwrap_or("?");
            let _ = write!(s, "call @{name}({})", args_str(f.get_args(*args).unwrap_or(&[])));
        }
        InstKind::CallExtern { ext, args, fixed } => {
            let name = m.externs.get(ext.index()).map(|e| e.name.as_str()).unwrap_or("?");
            let _ = write!(s, "call.extern @{name}({}) fixed={fixed}", args_str(f.get_args(*args).unwrap_or(&[])));
        }
        InstKind::FuncAddr(fi) => {
            let name = m.funcs.get(fi.index()).map(|f| f.name.as_str()).unwrap_or("?");
            let _ = write!(s, "func.addr @{name}");
        }
        InstKind::ExternAddr(x) => {
            let name = m.externs.get(x.index()).map(|e| e.name.as_str()).unwrap_or("?");
            let _ = write!(s, "extern.addr @{name}");
        }
        InstKind::CallIndirect { callee, sig, args } => {
            let _ = write!(s, "call.indirect {callee} {sig}({})", args_str(f.get_args(*args).unwrap_or(&[])));
        }
        InstKind::VBin { op, lanes, a, b } => {
            let _ = write!(s, "v.{}.{} {a}, {b}", op.name(), lanes.name());
        }
        InstKind::VUn { op, lanes, a } => {
            let _ = write!(s, "v.{op:?}.{} {a}", lanes.name());
        }
        InstKind::VCmp { cc, lanes, a, b } => {
            let c = match cc {
                VecCC::Int(c) => format!("{c:?}"),
                VecCC::Float(c) => format!("f{c:?}"),
            };
            let _ = write!(s, "v.cmp.{c}.{} {a}, {b}", lanes.name());
        }
        InstKind::VSplat { lanes, a } => {
            let _ = write!(s, "v.splat.{} {a}", lanes.name());
        }
        InstKind::VInsert { lanes, v, lane, a } => {
            let _ = write!(s, "v.insert.{} {v}[{lane}], {a}", lanes.name());
        }
        InstKind::VSelect { mask, a, b } => {
            let _ = write!(s, "v.select {mask}, {a}, {b}");
        }
        InstKind::CallResult { idx } => {
            let _ = write!(s, "call.result {idx}");
        }
        InstKind::SlotAddr(sl) => {
            let _ = write!(s, "slot.addr {sl}");
        }
        InstKind::StaticAddr(st) => {
            let _ = write!(s, "static.addr @{}", stname(m, *st));
        }
        InstKind::PtrAdd { ptr, idx, scale, off } => {
            let _ = write!(s, "ptr.add {ptr}");
            if let Some(i) = idx {
                let _ = write!(s, ", {i}*{scale}");
            }
            s.push_str(&off_str(*off));
        }
        InstKind::Load { ty, ptr, off } => {
            let _ = write!(s, "load.{} [{ptr}{}]", ty.name(), off_str(*off));
        }
        InstKind::Store { ty, ptr, off, val } => {
            let _ = write!(s, "store.{} [{ptr}{}], {val}", ty.name(), off_str(*off));
        }
        InstKind::MemCopy { dst, src, size } => {
            let _ = write!(s, "mem.copy {dst}, {src}, {size}");
        }
        InstKind::MemZero { dst, size } => {
            let _ = write!(s, "mem.zero {dst}, {size}");
        }
        InstKind::BoundsCheck { idx, len } => {
            let _ = write!(s, "check.bounds {idx}, {len}");
        }
        InstKind::SliceCheck { lo, hi, len } => {
            let _ = write!(s, "check.slice {lo}, {hi}, {len}");
        }
        InstKind::AtomicLoad { ty, ptr, order } => {
            let _ = write!(s, "atomic.load.{}.{} [{ptr}]", ty.name(), order.name());
        }
        InstKind::AtomicStore { ty, ptr, val, order } => {
            let _ = write!(s, "atomic.store.{}.{} [{ptr}], {val}", ty.name(), order.name());
        }
        InstKind::AtomicRmw { op, ty, ptr, val, order } => {
            let _ = write!(s, "atomic.{}.{}.{} [{ptr}], {val}", op.name(), ty.name(), order.name());
        }
        InstKind::AtomicCas { ty, ptr, expected, new, success, failure } => {
            let _ = write!(s, "atomic.cas.{}.{}.{} [{ptr}], {expected}, {new}", ty.name(), success.name(), failure.name());
        }
        InstKind::SpinHint => s.push_str("spin_hint"),
        InstKind::ReadCycleCounter { frequency: false } => s.push_str("read_cycle_counter"),
        InstKind::ReadCycleCounter { frequency: true } => s.push_str("read_cycle_counter_frequency"),
        InstKind::Alloca { size, align } => {
            let _ = write!(s, "alloca {size}, align {align}");
        }
        InstKind::Fence { order, thread } => {
            let _ = write!(s, "{}.{}", if *thread { "fence" } else { "signal_fence" }, order.name());
        }
    }
    s
}

pub fn func_str(m: &Module, f: &Func) -> String {
    let mut s = String::new();
    let link = match f.linkage {
        Linkage::Local => "local",
        Linkage::Export => "export",
    };
    let _ = writeln!(s, "func @{}{} {link} {{", f.name, sig_str(&f.sig));
    if !f.locals.is_empty() {
        let locals: Vec<String> = f.locals.iter().enumerate().map(|(i, t)| format!("l{i}:{}", t.name())).collect();
        let _ = writeln!(s, "  locals {}", locals.join(" "));
    }
    if !f.slots.is_empty() {
        let slots: Vec<String> = f.slots.iter().enumerate().map(|(i, sl)| format!("s{i}:{}@{}", sl.size, sl.align)).collect();
        let _ = writeln!(s, "  slots {}", slots.join(" "));
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(s, "b{bi}:");
        for inst in f.get_insts(b).unwrap_or(&[]) {
            let _ = writeln!(s, "  {}", inst_str(m, f, inst));
        }
        let t = match &b.term {
            Term::Jump(t) => format!("jump {t}"),
            Term::Br { cond, then_, else_ } => format!("br {cond}, {then_}, {else_}"),
            Term::Ret(Some(v)) => format!("ret {v}"),
            Term::Ret(None) => "ret".to_string(),
            Term::RetN(a) => format!("ret {}", args_str(f.get_args(*a).unwrap_or(&[]))),
            Term::Unreachable => "unreachable".to_string(),
        };
        let _ = writeln!(s, "  {t}");
    }
    s.push_str("}\n");
    s
}

pub fn module_str(m: &Module) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "module {}", m.name);
    for (i, d) in m.data.iter().enumerate() {
        let al = if d.align > 1 { format!(" align {}", d.align) } else { String::new() };
        let _ = writeln!(s, "data d{i} @{}{al} = {:?}", d.name, String::from_utf8_lossy(&d.bytes));
    }
    for (i, g) in m.globals.iter().enumerate() {
        let _ = writeln!(s, "global g{i} @{}: {} = {:#x}", g.name, g.ty.name(), g.init);
    }
    for (i, st) in m.statics.iter().enumerate() {
        let relocs: String = st
            .relocs
            .iter()
            .map(|(o, t)| match t {
                AddrOf::Data(d, a) => format!(" +{o}=@{}{}", m.data.get(d.index()).map(|x| x.name.as_str()).unwrap_or("?"), off_str(*a as i32)),
                AddrOf::Static(x, a) => format!(" +{o}=@{}{}", stname(m, *x), off_str(*a as i32)),
                AddrOf::Func(fi) => format!(" +{o}=@{}", m.funcs.get(fi.index()).map(|x| x.name.as_str()).unwrap_or("?")),
                AddrOf::Extern(x) => format!(" +{o}=@{}", m.externs.get(x.index()).map(|x| x.name.as_str()).unwrap_or("?")),
            })
            .collect();
        let tls = if st.thread_local { " thread_local" } else { "" };
        let _ = writeln!(s, "static st{i} @{}: {}@{}{tls} = {:02x?}{relocs}", st.name, st.size, st.align, st.init);
    }
    for (i, e) in m.externs.iter().enumerate() {
        let _ = writeln!(s, "extern x{i} @{}{}{}", e.name, sig_str(&e.sig), if e.variadic { " variadic" } else { "" });
    }
    for f in &m.funcs {
        s.push('\n');
        s.push_str(&func_str(m, f));
    }
    s
}

/// 64-bit FNV-1a. Stable across platforms and runs (unlike `std`'s randomized hasher).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Content fingerprint of one function (its printed form). Callee references are
/// printed by name, so a fingerprint changes when a callee is renamed but not when
/// an unrelated function is added before it. Groundwork for per-function caching.
pub fn func_fingerprint(m: &Module, f: &Func) -> u64 {
    fnv1a64(func_str(m, f).as_bytes())
}
