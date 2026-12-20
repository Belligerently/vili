//! Reference interpreter for OIR.
//!
//! It is the executable definition of OIR semantics: generated machine code must
//! behave exactly like this interpreter (checked by the differential tests).
//! Foreign calls are delegated to a [`Host`], so this crate stays free of FFI.

use crate::*;

/// A scalar runtime value: the bit pattern zero-extended to 64 bits
/// (`F32` values hold their IEEE single-precision bits).
pub type Bits = u64;

/// A value inside the interpreter: 128 bits, so a `V128` fits (M7.5); scalars are
/// zero-extended `Bits`.
pub type Val = u128;

/// A frame's values.
struct Vals(Vec<Val>);

impl Vals {
    /// Value `v` as a scalar.
    fn s(&self, v: ValueId) -> Bits {
        self.0[v.index()] as Bits
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrapKind {
    DivisionByZero,
    Unreachable,
    /// `BoundsCheck`/`SliceCheck` failed.
    Bounds,
    /// An access that is not valid (docs/OIR-MEMORY.md); the text names the kind.
    /// Natively such an access may fault, or may silently read or write other memory.
    InvalidAccess(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The program called a foreign `exit`-like function.
    Exit(i32),
    Trap(TrapKind),
    /// Interpreter limitation or host error (never a program behaviour).
    Error(String),
}

/// The address of an atomic access of `ty`, which must be aligned to its size (M7.5). An
/// interpreter address is an object number and an offset (`enc`, whose bias is 2^31), so
/// this checks the offset within the object: the machine address is aligned when the
/// object's own alignment is at least the access size, as the checker ensures.
fn atomic_addr(ty: Ty, p: Bits) -> Result<Bits, Stop> {
    let size = ty.bytes() as Bits;
    if !p.is_multiple_of(size) {
        return Err(Stop::Error(format!("misaligned atomic access of {} at {p:#x}", ty.name())));
    }
    Ok(p)
}

/// Outcome of running a program's C `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Exit(i32),
    Trap(TrapKind),
}

pub trait Host {
    /// Perform a foreign call. `args` carry their OIR types; for variadic callees,
    /// `args[fixed..]` are the promoted variadic arguments.
    fn call_extern(&mut self, name: &str, args: &[(Ty, Bits)], fixed: usize, mem: &Memory<'_>) -> Result<Option<Bits>, Stop>;
}

/// Read-only view of the program's memory for hosts (C strings, byte buffers).
/// An object's bytes, its initialization map (slots only) and the offset into it.
type View<'a> = (&'a [u8], Option<&'a [u8]>, usize);

pub struct Memory<'a> {
    heap: &'a Heap<'a>,
}

impl Memory<'_> {
    /// Bytes of the NUL-terminated string at `ptr` (without the terminator), if the
    /// string lies within one object and is initialized.
    pub fn read_cstr(&self, ptr: Bits) -> Option<Vec<u8>> {
        let (bytes, init, off) = self.heap.view(ptr)?;
        let rest = bytes.get(off..)?;
        let end = rest.iter().position(|&b| b == 0)?;
        if let Some(init) = init
            && init[off..=off + end].contains(&0)
        {
            return None;
        }
        Some(rest[..end].to_vec())
    }

    /// `n` initialized bytes at `ptr`, all within one object.
    pub fn read_bytes(&self, ptr: Bits, n: usize) -> Option<Vec<u8>> {
        let (bytes, init, off) = self.heap.view(ptr)?;
        let r = bytes.get(off..off.checked_add(n)?)?;
        if let Some(init) = init
            && init[off..off + n].contains(&0)
        {
            return None;
        }
        Some(r.to_vec())
    }
}

// ---- memory model (docs/OIR-MEMORY.md, "Interpreter model")
//
// A pointer is `(object + 1) << 32 | (offset + 2^31) mod 2^32`. Object numbers:
// data `d` is `d`, static `s` is `ndata + s`, stack slots get fresh numbers from
// `ndata + nstatics` upwards (never reused). Function addresses use the reserved
// object field `u32::MAX` with the function index as the offset field. Offsets more
// than 2^31 bytes outside an object are not tracked (they alias another object number).

const OFF_BIAS: u64 = 1 << 31;
const FUNC_OBJ: u64 = u32::MAX as u64;

fn enc(obj: u32, off: i64) -> Bits {
    ((obj as u64 + 1) << 32) | ((off as u64).wrapping_add(OFF_BIAS) & 0xffff_ffff)
}

pub fn data_ptr(d: DataId, offset: u32) -> Bits {
    enc(d.0, offset as i64)
}

pub fn func_ptr(f: FuncId) -> Bits {
    (FUNC_OBJ << 32) | f.0 as u64
}

/// Foreign function addresses: the function-object field with the top offset bit set.
const EXTERN_BIT: u64 = 1 << 31;

pub fn extern_ptr(x: ExternId) -> Bits {
    (FUNC_OBJ << 32) | EXTERN_BIT | x.0 as u64
}

/// A live stack slot object. `init[i]` is 1 once byte `i` has been written.
struct SlotObj {
    id: u32,
    bytes: Vec<u8>,
    init: Vec<u8>,
}

/// All memory objects of a running program.
pub struct Heap<'m> {
    module: &'m Module,
    statics: Vec<Vec<u8>>,
    nfixed: u32,
    next_id: u32,
    /// Live slot objects, sorted by id (they are created and destroyed in stack order).
    slots: Vec<SlotObj>,
    spare: Vec<(Vec<u8>, Vec<u8>)>,
}

enum Place {
    Data(usize),
    Static(usize),
    Slot(usize),
}

fn bad(what: String) -> Stop {
    Stop::Trap(TrapKind::InvalidAccess(what))
}

impl<'m> Heap<'m> {
    fn new(module: &'m Module) -> Self {
        let ndata = module.data.len() as u32;
        let statics = module
            .statics
            .iter()
            .map(|st| {
                let mut b = st.init.clone();
                b.resize(st.size as usize, 0);
                for &(off, t) in &st.relocs {
                    let v = match t {
                        AddrOf::Data(d, a) => data_ptr(d, a),
                        AddrOf::Static(x, a) => enc(ndata + x.0, a as i64),
                        AddrOf::Func(f) => func_ptr(f),
                        AddrOf::Extern(x) => extern_ptr(x),
                    };
                    b[off as usize..off as usize + 8].copy_from_slice(&v.to_le_bytes());
                }
                b
            })
            .collect();
        let nfixed = ndata + module.statics.len() as u32;
        Heap { module, statics, nfixed, next_id: nfixed, slots: Vec::new(), spare: Vec::new() }
    }

    /// Create the slot objects of one activation; returns the first object number.
    fn push_frame(&mut self, slots: &[Slot]) -> Result<u32, Stop> {
        let base = self.next_id;
        if (base as u64) + slots.len() as u64 >= FUNC_OBJ - 1 {
            return Err(Stop::Error("too many stack slot objects for the interpreter".into()));
        }
        for (i, sl) in slots.iter().enumerate() {
            let (mut bytes, mut init) = self.spare.pop().unwrap_or_default();
            bytes.clear();
            bytes.resize(sl.size as usize, 0);
            init.clear();
            init.resize(sl.size as usize, 0);
            self.slots.push(SlotObj { id: base + i as u32, bytes, init });
        }
        self.next_id = base + slots.len() as u32;
        Ok(base)
    }

    /// A new stack object of `size` bytes (`alloca`), released by [`Self::truncate`].
    fn push_object(&mut self, size: usize) -> Result<Bits, Stop> {
        let id = self.next_id;
        if id as u64 >= FUNC_OBJ - 1 || size > 1 << 30 {
            return Err(Stop::Error("alloca exceeds the interpreter's limits".into()));
        }
        let (mut bytes, mut init) = self.spare.pop().unwrap_or_default();
        bytes.clear();
        bytes.resize(size, 0);
        init.clear();
        init.resize(size, 0);
        self.slots.push(SlotObj { id, bytes, init });
        self.next_id = id + 1;
        Ok(enc(id, 0))
    }

    /// Release the stack objects above the first `n`.
    fn truncate(&mut self, n: usize) {
        while self.slots.len() > n {
            self.pop_frame(1);
        }
    }

    fn pop_frame(&mut self, n: usize) {
        for _ in 0..n {
            if let Some(o) = self.slots.pop()
                && self.spare.len() < 64
            {
                self.spare.push((o.bytes, o.init));
            }
        }
    }

    /// Find the object of `ptr`: (place, offset).
    fn locate(&self, ptr: Bits) -> Result<(Place, i64), String> {
        let obj = ptr >> 32;
        if obj == 0 {
            return Err(if ptr == 0 { "null pointer".into() } else { format!("foreign pointer {ptr:#x}") });
        }
        if obj == FUNC_OBJ {
            return Err("access through a function address".into());
        }
        let id = (obj - 1) as u32;
        let off = (ptr & 0xffff_ffff) as i64 - OFF_BIAS as i64;
        let ndata = self.module.data.len() as u32;
        if id < ndata {
            return Ok((Place::Data(id as usize), off));
        }
        if id < self.nfixed {
            return Ok((Place::Static((id - ndata) as usize), off));
        }
        match self.slots.binary_search_by_key(&id, |o| o.id) {
            Ok(i) => Ok((Place::Slot(i), off)),
            Err(_) if id < self.next_id => Err("stack slot used after its function returned".into()),
            Err(_) => Err(format!("foreign pointer {ptr:#x}")),
        }
    }

    fn size(&self, p: &Place) -> usize {
        match *p {
            Place::Data(d) => self.module.data[d].bytes.len(),
            Place::Static(s) => self.statics[s].len(),
            Place::Slot(i) => self.slots[i].bytes.len(),
        }
    }

    fn range(&self, what: &str, ptr: Bits, n: usize, write: bool) -> Result<(Place, usize), Stop> {
        let (p, off) = self.locate(ptr).map_err(|e| bad(format!("{what}: {e}")))?;
        let size = self.size(&p);
        if off < 0 || off as u64 + n as u64 > size as u64 {
            return Err(bad(format!("{what}: out of bounds ({n} bytes at offset {off} of a {size}-byte object)")));
        }
        if write && matches!(p, Place::Data(_)) {
            return Err(bad(format!("{what}: write to read-only data")));
        }
        Ok((p, off as usize))
    }

    /// Bytes, initialization map (slots only) and offset of the object `ptr` points into.
    fn view(&self, ptr: Bits) -> Option<View<'_>> {
        let (p, off) = self.locate(ptr).ok()?;
        if off < 0 {
            return None;
        }
        let off = off as usize;
        Some(match p {
            Place::Data(d) => (&self.module.data[d].bytes[..], None, off),
            Place::Static(s) => (&self.statics[s][..], None, off),
            Place::Slot(i) => (&self.slots[i].bytes[..], Some(&self.slots[i].init[..]), off),
        })
    }

    fn read(&self, what: &str, ptr: Bits, n: usize) -> Result<(Vec<u8>, Vec<u8>), Stop> {
        let (p, off) = self.range(what, ptr, n, false)?;
        Ok(match p {
            Place::Data(d) => (self.module.data[d].bytes[off..off + n].to_vec(), vec![1; n]),
            Place::Static(s) => (self.statics[s][off..off + n].to_vec(), vec![1; n]),
            Place::Slot(i) => (self.slots[i].bytes[off..off + n].to_vec(), self.slots[i].init[off..off + n].to_vec()),
        })
    }

    fn write(&mut self, what: &str, ptr: Bits, bytes: &[u8], init: Option<&[u8]>) -> Result<(), Stop> {
        let n = bytes.len();
        let (p, off) = self.range(what, ptr, n, true)?;
        match p {
            Place::Data(_) => unreachable!(),
            Place::Static(s) => self.statics[s][off..off + n].copy_from_slice(bytes),
            Place::Slot(i) => {
                let o = &mut self.slots[i];
                o.bytes[off..off + n].copy_from_slice(bytes);
                match init {
                    Some(m) => o.init[off..off + n].copy_from_slice(m),
                    None => o.init[off..off + n].fill(1),
                }
            }
        }
        Ok(())
    }

    pub fn load(&self, ty: Ty, addr: Bits) -> Result<Bits, Stop> {
        let n = ty.bytes() as usize;
        let (b, init) = self.read("load", addr, n)?;
        if init.contains(&0) {
            return Err(bad(format!("load: read of uninitialized memory ({n} bytes at {addr:#x})")));
        }
        let mut buf = [0u8; 8];
        buf[..n].copy_from_slice(&b);
        Ok(u64::from_le_bytes(buf))
    }

    /// Read 16 bytes as a vector (M7.5).
    pub fn load128(&self, addr: Bits) -> Result<u128, Stop> {
        let (b, init) = self.read("load", addr, 16)?;
        if init.contains(&0) {
            return Err(bad(format!("load: read of uninitialized memory (16 bytes at {addr:#x})")));
        }
        Ok(u128::from_le_bytes(b.try_into().expect("16 bytes")))
    }

    pub fn store128(&mut self, addr: Bits, v: u128) -> Result<(), Stop> {
        self.write("store", addr, &v.to_le_bytes(), None)
    }

    pub fn store(&mut self, ty: Ty, addr: Bits, v: Bits) -> Result<(), Stop> {
        let n = ty.bytes() as usize;
        self.write("store", addr, &v.to_le_bytes()[..n], None)
    }

    pub fn copy(&mut self, dst: Bits, src: Bits, n: usize) -> Result<(), Stop> {
        if n == 0 {
            return Ok(());
        }
        // The ranges may overlap (M5.5: `p^ = q^` through any two pointers is valid Odin):
        // the whole source is read before anything is written, as `memmove`.
        let (b, init) = self.read("mem.copy source", src, n)?;
        self.write("mem.copy destination", dst, &b, Some(&init))
    }

    pub fn zero(&mut self, dst: Bits, n: usize) -> Result<(), Stop> {
        if n == 0 {
            return Ok(());
        }
        self.write("mem.zero", dst, &vec![0; n], None)
    }

    /// C `memmove` (overlap allowed; M4).
    pub fn move_bytes(&mut self, dst: Bits, src: Bits, n: usize) -> Result<(), Stop> {
        if n == 0 {
            return Ok(());
        }
        let (b, init) = self.read("memmove source", src, n)?;
        self.write("memmove destination", dst, &b, Some(&init))
    }

    /// C `memset` (M4).
    pub fn fill(&mut self, dst: Bits, byte: u8, n: usize) -> Result<(), Stop> {
        if n == 0 {
            return Ok(());
        }
        self.write("memset", dst, &vec![byte; n], None)
    }
}

pub fn mask(ty: Ty) -> u64 {
    if ty.bits() >= 64 { u64::MAX } else { (1u64 << ty.bits()) - 1 }
}

pub fn sext(v: Bits, ty: Ty) -> i64 {
    let bits = ty.bits();
    if bits >= 64 {
        v as i64
    } else {
        let shift = 64 - bits;
        ((v << shift) as i64) >> shift
    }
}

fn f32_of(v: Bits) -> f32 {
    f32::from_bits(v as u32)
}
fn f64_of(v: Bits) -> f64 {
    f64::from_bits(v)
}
fn float_bits(ty: Ty, x: f64) -> Bits {
    if ty == Ty::F32 { (x as f32).to_bits() as u64 } else { x.to_bits() }
}

pub fn eval_bin(op: BinOp, ty: Ty, a: Bits, b: Bits) -> Result<Bits, TrapKind> {
    let m = mask(ty);
    let bits = ty.bits() as u64;
    Ok(match op {
        BinOp::Add => a.wrapping_add(b) & m,
        BinOp::Sub => a.wrapping_sub(b) & m,
        BinOp::Mul => a.wrapping_mul(b) & m,
        BinOp::UMulHi => (((a & m) as u128 * (b & m) as u128) >> bits) as u64 & m,
        BinOp::And => a & b,
        BinOp::Or => a | b,
        BinOp::Xor => a ^ b,
        BinOp::UDiv | BinOp::URem | BinOp::SDiv | BinOp::SRem if b & m == 0 => {
            return Err(TrapKind::DivisionByZero);
        }
        BinOp::UDiv => a / b,
        BinOp::URem => a % b,
        BinOp::SDiv => {
            let (sa, sb) = (sext(a, ty), sext(b, ty));
            if sb == -1 { sa.wrapping_neg() as u64 & m } else { (sa / sb) as u64 & m }
        }
        BinOp::SRem => {
            let (sa, sb) = (sext(a, ty), sext(b, ty));
            if sb == -1 { 0 } else { (sa % sb) as u64 & m }
        }
        BinOp::Shl => {
            if b >= bits {
                0
            } else {
                (a << b) & m
            }
        }
        BinOp::LShr => {
            if b >= bits {
                0
            } else {
                a >> b
            }
        }
        BinOp::AShr => {
            let sa = sext(a, ty);
            if b >= bits { (if sa < 0 { -1i64 } else { 0 }) as u64 & m } else { (sa >> b) as u64 & m }
        }
        BinOp::FAdd | BinOp::FSub | BinOp::FMul | BinOp::FDiv => {
            if ty == Ty::F32 {
                let (x, y) = (f32_of(a), f32_of(b));
                let r = match op {
                    BinOp::FAdd => x + y,
                    BinOp::FSub => x - y,
                    BinOp::FMul => x * y,
                    _ => x / y,
                };
                r.to_bits() as u64
            } else {
                let (x, y) = (f64_of(a), f64_of(b));
                let r = match op {
                    BinOp::FAdd => x + y,
                    BinOp::FSub => x - y,
                    BinOp::FMul => x * y,
                    _ => x / y,
                };
                r.to_bits()
            }
        }
    })
}

pub fn eval_un(op: UnOp, ty: Ty, a: Bits) -> Bits {
    match op {
        UnOp::Neg => a.wrapping_neg() & mask(ty),
        UnOp::Not => !a & mask(ty),
        UnOp::FNeg => {
            if ty == Ty::F32 {
                a ^ 0x8000_0000
            } else {
                a ^ 0x8000_0000_0000_0000
            }
        }
        UnOp::Clz => {
            let bits = ty.bits();
            let x = a & mask(ty);
            (x.leading_zeros() - (64 - bits)) as u64
        }
        UnOp::Ctz => {
            let x = a & mask(ty);
            if x == 0 { ty.bits() as u64 } else { x.trailing_zeros() as u64 }
        }
        UnOp::Bswap => {
            let bits = ty.bits();
            (a & mask(ty)).swap_bytes() >> (64 - bits)
        }
        UnOp::FSqrt | UnOp::FCeil | UnOp::FFloor | UnOp::FTrunc | UnOp::FNearest => {
            if ty == Ty::F32 {
                let x = f32::from_bits(a as u32);
                (match op {
                    UnOp::FSqrt => x.sqrt(),
                    UnOp::FCeil => x.ceil(),
                    UnOp::FFloor => x.floor(),
                    UnOp::FTrunc => x.trunc(),
                    _ => x.round_ties_even(),
                })
                .to_bits() as u64
            } else {
                let x = f64::from_bits(a);
                (match op {
                    UnOp::FSqrt => x.sqrt(),
                    UnOp::FCeil => x.ceil(),
                    UnOp::FFloor => x.floor(),
                    UnOp::FTrunc => x.trunc(),
                    _ => x.round_ties_even(),
                })
                .to_bits()
            }
        }
    }
}

pub fn eval_icmp(cc: IntCC, ty: Ty, a: Bits, b: Bits) -> bool {
    let (sa, sb) = (sext(a, ty), sext(b, ty));
    match cc {
        IntCC::Eq => a == b,
        IntCC::Ne => a != b,
        IntCC::Slt => sa < sb,
        IntCC::Sle => sa <= sb,
        IntCC::Sgt => sa > sb,
        IntCC::Sge => sa >= sb,
        IntCC::Ult => a < b,
        IntCC::Ule => a <= b,
        IntCC::Ugt => a > b,
        IntCC::Uge => a >= b,
    }
}

pub fn eval_fcmp(cc: FloatCC, ty: Ty, a: Bits, b: Bits) -> bool {
    let (x, y) = if ty == Ty::F32 { (f32_of(a) as f64, f32_of(b) as f64) } else { (f64_of(a), f64_of(b)) };
    match cc {
        FloatCC::Eq => x == y,
        FloatCC::Ne => x != y,
        FloatCC::Lt => x < y,
        FloatCC::Le => x <= y,
        FloatCC::Gt => x > y,
        FloatCC::Ge => x >= y,
    }
}

pub fn eval_cast(op: CastOp, from: Ty, to: Ty, a: Bits) -> Bits {
    let fval = || if from == Ty::F32 { f32_of(a) as f64 } else { f64_of(a) };
    match op {
        CastOp::Sext => sext(a, from) as u64 & mask(to),
        CastOp::Zext => a,
        CastOp::Trunc => a & mask(to),
        CastOp::FPromote => (f32_of(a) as f64).to_bits(),
        CastOp::FDemote => (f64_of(a) as f32).to_bits() as u64,
        CastOp::SIntToF => {
            let s = sext(a, from);
            if to == Ty::F32 { (s as f32).to_bits() as u64 } else { (s as f64).to_bits() }
        }
        CastOp::UIntToF => {
            if to == Ty::F32 {
                (a as f32).to_bits() as u64
            } else {
                (a as f64).to_bits()
            }
        }
        // Rust's float→int `as` saturates and maps NaN to 0: exactly AArch64 fcvtzs/fcvtzu.
        // Saturation width: 32 bits for an f32 source and a target of at most 32 bits,
        // otherwise 64 bits (see `CastOp::FToSInt`).
        CastOp::FToSInt if from == Ty::F32 && to.bits() <= 32 => (fval() as i32) as u32 as u64 & mask(to),
        CastOp::FToUInt if from == Ty::F32 && to.bits() <= 32 => (fval() as u32) as u64 & mask(to),
        CastOp::FToSInt => (fval() as i64) as u64 & mask(to),
        CastOp::FToUInt => (fval() as u64) & mask(to),
        CastOp::PtrToInt | CastOp::IntToPtr => a,
    }
}

/// Lane `i` of `v` read as `l` (its bits, zero-extended).
fn lane_of(v: u128, l: Lanes, i: u32) -> Bits {
    let b = l.lane().bits();
    ((v >> (i * b)) as u64) & mask(l.lane())
}

/// `v` with lane `i` replaced by the low bits of `x`.
fn with_lane(v: u128, l: Lanes, i: u32, x: Bits) -> u128 {
    let b = l.lane().bits();
    let m = (mask(l.lane()) as u128) << (i * b);
    (v & !m) | (((x & mask(l.lane())) as u128) << (i * b))
}

fn lanewise(l: Lanes, a: u128, b: u128, mut f: impl FnMut(Bits, Bits) -> Bits) -> u128 {
    (0..l.count()).fold(0u128, |r, i| with_lane(r, l, i, f(lane_of(a, l, i), lane_of(b, l, i))))
}

/// A lane-wise vector operation (M7.5), defined by the scalar operations.
pub fn eval_vbin(op: VecOp, l: Lanes, a: u128, b: u128) -> u128 {
    let t = l.lane();
    let ord = |c: IntCC, x: Bits, y: Bits| eval_icmp(c, t, x, y);
    lanewise(l, a, b, |x, y| match op {
        VecOp::Add if l.is_float() => eval_bin(BinOp::FAdd, t, x, y).expect("no trap"),
        VecOp::Sub if l.is_float() => eval_bin(BinOp::FSub, t, x, y).expect("no trap"),
        VecOp::Mul if l.is_float() => eval_bin(BinOp::FMul, t, x, y).expect("no trap"),
        VecOp::Div => eval_bin(BinOp::FDiv, t, x, y).expect("no trap"),
        VecOp::Add => eval_bin(BinOp::Add, t, x, y).expect("no trap"),
        VecOp::Sub => eval_bin(BinOp::Sub, t, x, y).expect("no trap"),
        VecOp::Mul => eval_bin(BinOp::Mul, t, x, y).expect("no trap"),
        VecOp::And => x & y,
        VecOp::Or => x | y,
        VecOp::Xor => x ^ y,
        VecOp::AndNot => x & !y & mask(t),
        VecOp::SMin => {
            if ord(IntCC::Slt, x, y) {
                x
            } else {
                y
            }
        }
        VecOp::SMax => {
            if ord(IntCC::Sgt, x, y) {
                x
            } else {
                y
            }
        }
        VecOp::UMin => {
            if ord(IntCC::Ult, x, y) {
                x
            } else {
                y
            }
        }
        VecOp::UMax => {
            if ord(IntCC::Ugt, x, y) {
                x
            } else {
                y
            }
        }
        VecOp::SAddSat | VecOp::SSubSat => {
            let bits = t.bits();
            let (lo, hi) = (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1);
            let (a, b) = (sext(x, t) as i128, sext(y, t) as i128);
            let r = if op == VecOp::SAddSat { a + b } else { a - b };
            (r.clamp(lo, hi) as u64) & (u64::MAX >> (64 - bits))
        }
        VecOp::Ushl | VecOp::Sshl => {
            let bits = t.bits() as i64;
            let m = u64::MAX >> (64 - bits);
            let a = y as u8 as i8 as i64;
            if a >= 0 {
                if a >= bits { 0 } else { (x << a) & m }
            } else if op == VecOp::Ushl {
                if -a >= bits { 0 } else { (x & m) >> -a }
            } else {
                ((sext(x, t) >> (-a).min(63)) as u64) & m
            }
        }
        VecOp::UAddSat | VecOp::USubSat => {
            let bits = t.bits();
            let m = u64::MAX >> (64 - bits);
            if op == VecOp::UAddSat { (x as u128 + y as u128).min(m as u128) as u64 } else { x.saturating_sub(y) }
        }
        VecOp::FMin => {
            if eval_fcmp(FloatCC::Lt, t, x, y) {
                x
            } else {
                y
            }
        }
        VecOp::FMax => {
            if eval_fcmp(FloatCC::Gt, t, x, y) {
                x
            } else {
                y
            }
        }
    })
}

pub fn eval_vun(op: VecUn, l: Lanes, a: u128) -> u128 {
    let t = l.lane();
    lanewise(l, a, 0, |x, _| match op {
        VecUn::Neg if l.is_float() => eval_un(UnOp::FNeg, t, x),
        VecUn::Neg => eval_un(UnOp::Neg, t, x),
        VecUn::Not => !x & mask(t),
    })
}

pub fn eval_vcmp(cc: VecCC, l: Lanes, a: u128, b: u128) -> u128 {
    let t = l.lane();
    lanewise(l, a, b, |x, y| {
        let r = match cc {
            VecCC::Int(c) => eval_icmp(c, t, x, y),
            VecCC::Float(c) => eval_fcmp(c, t, x, y),
        };
        if r { mask(t) } else { 0 }
    })
}

pub fn eval_vsplat(l: Lanes, x: Bits) -> u128 {
    (0..l.count()).fold(0u128, |r, i| with_lane(r, l, i, x))
}

/// Maximum OIR call depth. Deeper recursion is reported as an interpreter limitation
/// (`Stop::Error`), never as a program behaviour: whether a compiled program overflows
/// its 8 MiB native stack depends on the backend's frame sizes.
pub const MAX_DEPTH: usize = 20_000;
/// Stack for a thread running the interpreter: each OIR call is one native `exec` frame
/// (locals and values live on the heap). Measured in M7, after the atomics and `alloca`
/// were added to `exec`: `MAX_DEPTH` needs 128–136 MiB unoptimized (about 7 KiB a frame) and
/// 12–16 MiB optimized. (M6.5 measured 2.1 and 0.35 KiB; at 128 MiB the unoptimized
/// frontend-only build then overflowed: found by `scripts/verify.sh full`.) Checked by
/// `deepest_recursion_fits_the_stack`; only touched pages become resident.
pub const INTERP_STACK: usize = 256 << 20;

pub struct Interpreter<'m, H: Host> {
    module: &'m Module,
    host: H,
    globals: Vec<Bits>,
    heap: Heap<'m>,
    depth: usize,
    /// Further results (`Sig::rets`) of the most recent return, read by `CallResult`.
    extra: Vec<Val>,
    /// Number of OIR instructions executed (a deterministic work counter).
    pub steps: u64,
}

impl<'m, H: Host> Interpreter<'m, H> {
    pub fn new(module: &'m crate::verify::Verified, host: H) -> Self {
        let module: &'m Module = module;
        let globals = module.globals.iter().map(|g| g.init).collect();
        Interpreter { module, host, globals, heap: Heap::new(module), depth: 0, extra: Vec::new(), steps: 0 }
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// Run the function named `entry` (the C `main`, returning i32) and report how the
    /// program ended. Call this on a thread with a large stack (frames recurse natively).
    pub fn run_main(&mut self, entry: &str) -> Result<Outcome, String> {
        let f = self.module.func_by_name(entry).ok_or_else(|| format!("no entry function `{entry}`"))?;
        let nparams = self.module.funcs[f.index()].sig.params.len();
        match self.call(f, &vec![0; nparams]) {
            Ok(v) => Ok(Outcome::Exit(sext(v.unwrap_or(0) as Bits, Ty::I32) as i32)),
            Err(Stop::Exit(c)) => Ok(Outcome::Exit(c)),
            Err(Stop::Trap(t)) => Ok(Outcome::Trap(t)),
            Err(Stop::Error(e)) => Err(e),
        }
    }

    /// The C memory functions, which act on interpreter memory (M4: the runtime's
    /// `mem_copy`/`mem_zero` lower to them). `None` for any other function.
    fn libc_memory(&mut self, name: &str, a: &[(Ty, Bits)]) -> Result<Option<Bits>, Stop> {
        match name {
            "memmove" | "memcpy" => {
                self.heap.move_bytes(a[0].1, a[1].1, a[2].1 as usize)?;
                Ok(Some(a[0].1))
            }
            "memset" => {
                self.heap.fill(a[0].1, a[1].1 as u8, a[2].1 as usize)?;
                Ok(Some(a[0].1))
            }
            _ => Ok(None),
        }
    }

    /// Call function `fid` with scalar arguments; its scalar result (M7.5: vectors are
    /// passed only between OIR functions, through `call_v`).
    pub fn call(&mut self, fid: FuncId, args: &[Bits]) -> Result<Option<Bits>, Stop> {
        let a: Vec<Val> = args.iter().map(|&b| b as Val).collect();
        Ok(self.call_v(fid, &a)?.map(|v| v as Bits))
    }

    fn call_v(&mut self, fid: FuncId, args: &[Val]) -> Result<Option<Val>, Stop> {
        if self.depth >= MAX_DEPTH {
            return Err(Stop::Error(format!("call depth exceeds the interpreter's limit of {MAX_DEPTH}")));
        }
        self.depth += 1;
        let mark = self.heap.slots.len();
        let slots = &self.module.funcs[fid.index()].slots;
        let r = if slots.is_empty() {
            self.exec(fid, args, 0)
        } else {
            match self.heap.push_frame(slots) {
                Ok(base) => {
                    let r = self.exec(fid, args, base);
                    self.heap.pop_frame(slots.len());
                    r
                }
                Err(e) => Err(e),
            }
        };
        // `alloca` objects of this call.
        self.heap.truncate(mark);
        self.depth -= 1;
        r
    }

    fn exec(&mut self, fid: FuncId, args: &[Val], slot_base: u32) -> Result<Option<Val>, Stop> {
        let m = self.module;
        let f = &m.funcs[fid.index()];
        let mut locals = vec![0 as Val; f.locals.len()];
        locals[..args.len()].copy_from_slice(args);
        // Values are 128 bits wide so a `V128` fits (M7.5); a scalar is zero-extended, and
        // `vals.s(v)` reads one as `Bits`.
        let mut vals = Vals(vec![0 as Val; f.value_types.len()]);
        let mut bb = BlockId(0);
        loop {
            let block = &f.blocks[bb.index()];
            for inst in f.insts_of(block) {
                self.steps += 1;
                let r: Option<Val> = match &inst.kind {
                    InstKind::LocalGet(l) => Some(locals[l.index()]),
                    InstKind::LocalSet(l, v) => {
                        locals[l.index()] = vals.0[v.index()];
                        None
                    }
                    InstKind::Load { ty: Ty::V128, ptr, off } => Some(self.heap.load128(vals.s(*ptr).wrapping_add(*off as i64 as u64))?),
                    InstKind::Store { ty: Ty::V128, ptr, off, val } => {
                        self.heap.store128(vals.s(*ptr).wrapping_add(*off as i64 as u64), vals.0[val.index()])?;
                        None
                    }
                    InstKind::VBin { op, lanes, a, b } => Some(eval_vbin(*op, *lanes, vals.0[a.index()], vals.0[b.index()])),
                    InstKind::VUn { op, lanes, a } => Some(eval_vun(*op, *lanes, vals.0[a.index()])),
                    InstKind::VCmp { cc, lanes, a, b } => Some(eval_vcmp(*cc, *lanes, vals.0[a.index()], vals.0[b.index()])),
                    InstKind::VSplat { lanes, a } => Some(eval_vsplat(*lanes, vals.s(*a))),
                    InstKind::VInsert { lanes, v, lane, a } => Some(with_lane(vals.0[v.index()], *lanes, u32::from(*lane), vals.s(*a))),
                    InstKind::VSelect { mask, a, b } => {
                        let k = vals.0[mask.index()];
                        Some((k & vals.0[a.index()]) | (!k & vals.0[b.index()]))
                    }
                    InstKind::Call { func, args } => {
                        let a: Vec<Val> = f.args(*args).iter().map(|v| vals.0[v.index()]).collect();
                        self.call_v(*func, &a)?
                    }
                    InstKind::CallIndirect { callee, args, .. } if vals.s(*callee) >> 32 == FUNC_OBJ && vals.s(*callee) & EXTERN_BIT == 0 => {
                        let a: Vec<Val> = f.args(*args).iter().map(|v| vals.0[v.index()]).collect();
                        self.call_v(FuncId((vals.s(*callee) & 0xffff_ffff) as u32), &a)?
                    }
                    InstKind::CallResult { idx } => Some(self.extra[*idx as usize - 1]),
                    kind => self.scalar_inst(f, kind, &mut vals, slot_base)?.map(Val::from),
                };
                if let (Some(dst), Some(v)) = (inst.result, r) {
                    vals.0[dst.index()] = v;
                }
            }
            match &block.term {
                Term::Jump(t) => bb = *t,
                Term::Br { cond, then_, else_ } => bb = if vals.s(*cond) != 0 { *then_ } else { *else_ },
                Term::Ret(v) => return Ok(v.map(|v| vals.0[v.index()])),
                Term::RetN(a) => {
                    let r = f.args(*a);
                    self.extra.clear();
                    self.extra.extend(r[1..].iter().map(|v| vals.0[v.index()]));
                    return Ok(Some(vals.0[r[0].index()]));
                }
                Term::Unreachable => return Err(Stop::Trap(TrapKind::Unreachable)),
            }
        }
    }

    /// An instruction with scalar operands and result (everything but locals, vectors and
    /// calls to OIR functions).
    fn scalar_inst(&mut self, f: &Func, kind: &InstKind, vals: &mut Vals, slot_base: u32) -> Result<Option<Bits>, Stop> {
        let m = self.module;
        Ok(match kind {
            InstKind::Iconst { imm, .. } => Some(*imm),
            InstKind::Fconst { ty, value } => Some(float_bits(*ty, *value)),
            InstKind::GlobalGet(g) => Some(self.globals[g.index()]),
            InstKind::GlobalSet(g, v) => {
                self.globals[g.index()] = vals.s(*v);
                None
            }
            InstKind::DataAddr(d) => Some(data_ptr(*d, 0)),
            InstKind::Bin { op, ty, a, b } => Some(eval_bin(*op, *ty, vals.s(*a), vals.s(*b)).map_err(Stop::Trap)?),
            InstKind::Un { op, ty, a } => Some(eval_un(*op, *ty, vals.s(*a))),
            InstKind::Icmp { cc, ty, a, b } => Some(eval_icmp(*cc, *ty, vals.s(*a), vals.s(*b)) as u64),
            InstKind::Fcmp { cc, ty, a, b } => Some(eval_fcmp(*cc, *ty, vals.s(*a), vals.s(*b)) as u64),
            InstKind::Cast { op, from, to, a } => Some(eval_cast(*op, *from, *to, vals.s(*a))),
            InstKind::CallExtern { ext, args, fixed } => {
                let e = &m.externs[ext.index()];
                let a: Vec<(Ty, Bits)> = f.args(*args).iter().map(|v| (f.value_types[v.index()], vals.s(*v))).collect();
                if a.iter().any(|&(t, _)| t == Ty::V128) || e.sig.ret.is_some_and(|r| r.ty == Ty::V128) {
                    return Err(Stop::Error(format!(
                        "the interpreter cannot call `{}`: vector arguments and results of foreign functions are not modelled",
                        e.name
                    )));
                }
                if !e.sig.rets.is_empty() {
                    return Err(Stop::Error(format!("the interpreter cannot call `{}`: foreign functions with several results are not modelled", e.name)));
                }
                let r = match self.libc_memory(&e.name, &a)? {
                    Some(r) => Some(r),
                    None => {
                        let mem = Memory { heap: &self.heap };
                        self.host.call_extern(&e.name, &a, *fixed as usize, &mem)?
                    }
                };
                // Narrow C results are only defined in their low bits.
                r.map(|bits| bits & e.sig.ret.map(|p| mask(p.ty)).unwrap_or(u64::MAX))
            }
            InstKind::FuncAddr(fi) => Some(func_ptr(*fi)),
            InstKind::ExternAddr(x) => Some(extern_ptr(*x)),
            InstKind::CallIndirect { callee, args, sig } => {
                let p = vals.s(*callee);
                if p >> 32 != FUNC_OBJ {
                    return Err(Stop::Error(format!("indirect call through a non-function address {p:#x}")));
                }
                if p & EXTERN_BIT != 0 {
                    let x = ExternId((p & 0x7fff_ffff) as u32);
                    let e = &m.externs[x.index()];
                    let a: Vec<(Ty, Bits)> = f.args(*args).iter().map(|v| (f.value_types[v.index()], vals.s(*v))).collect();
                    let r = match self.libc_memory(&e.name, &a)? {
                        Some(r) => Some(r),
                        None => {
                            let mem = Memory { heap: &self.heap };
                            self.host.call_extern(&e.name, &a, a.len(), &mem)?
                        }
                    };
                    r.map(|bits| bits & m.sigs[sig.index()].ret.map(|p| mask(p.ty)).unwrap_or(u64::MAX))
                } else {
                    unreachable!("a call to an OIR function is handled by `exec`")
                }
            }
            InstKind::SlotAddr(sl) => Some(enc(slot_base + sl.0, 0)),
            InstKind::StaticAddr(st) => Some(enc(m.data.len() as u32 + st.0, 0)),
            InstKind::PtrAdd { ptr, idx, scale, off } => {
                let i = idx.map_or(0, |i| vals.s(i));
                Some(vals.s(*ptr).wrapping_add(i.wrapping_mul(*scale as u64)).wrapping_add(*off as i64 as u64))
            }
            InstKind::Load { ty, ptr, off } => Some(self.heap.load(*ty, vals.s(*ptr).wrapping_add(*off as i64 as u64))?),
            InstKind::Store { ty, ptr, off, val } => {
                self.heap.store(*ty, vals.s(*ptr).wrapping_add(*off as i64 as u64), vals.s(*val) & mask(*ty))?;
                None
            }
            InstKind::MemCopy { dst, src, size } => {
                self.heap.copy(vals.s(*dst), vals.s(*src), *size as usize)?;
                None
            }
            InstKind::MemZero { dst, size } => {
                self.heap.zero(vals.s(*dst), *size as usize)?;
                None
            }
            InstKind::BoundsCheck { idx, len } => {
                if vals.s(*idx) >= vals.s(*len) {
                    return Err(Stop::Trap(TrapKind::Bounds));
                }
                None
            }
            InstKind::SliceCheck { lo, hi, len } => {
                let (lo, hi, len) = (vals.s(*lo), vals.s(*hi), vals.s(*len));
                if lo > hi || hi > len {
                    return Err(Stop::Trap(TrapKind::Bounds));
                }
                None
            }
            // M7: the interpreter runs one thread, so atomics are plain accesses.
            // M7.5: their addresses must be aligned to their size (INVARIANTS §9
            // item 4: the checker requires it; arm64 faults on a misaligned
            // exclusive or LSE access), checked here as an interpreter error.
            InstKind::AtomicLoad { ty, ptr, .. } => Some(self.heap.load(*ty, atomic_addr(*ty, vals.s(*ptr))?)?),
            InstKind::AtomicStore { ty, ptr, val, .. } => {
                self.heap.store(*ty, atomic_addr(*ty, vals.s(*ptr))?, vals.s(*val) & mask(*ty))?;
                None
            }
            InstKind::AtomicRmw { op, ty, ptr, val, .. } => {
                let p = atomic_addr(*ty, vals.s(*ptr))?;
                let old = self.heap.load(*ty, p)?;
                let v = vals.s(*val);
                let new = match op {
                    RmwOp::Add => old.wrapping_add(v),
                    RmwOp::Sub => old.wrapping_sub(v),
                    RmwOp::And => old & v,
                    RmwOp::Nand => !(old & v),
                    RmwOp::Or => old | v,
                    RmwOp::Xor => old ^ v,
                    RmwOp::Xchg => v,
                };
                self.heap.store(*ty, p, new & mask(*ty))?;
                Some(old)
            }
            InstKind::AtomicCas { ty, ptr, expected, new, .. } => {
                let p = atomic_addr(*ty, vals.s(*ptr))?;
                let old = self.heap.load(*ty, p)?;
                if old & mask(*ty) == vals.s(*expected) & mask(*ty) {
                    self.heap.store(*ty, p, vals.s(*new) & mask(*ty))?;
                }
                Some(old)
            }
            InstKind::Fence { .. } | InstKind::SpinHint => None,
            // The executed-instruction count (M7): it only increases, as a hardware
            // counter does; the interpreter has no clock. Its "frequency": the
            // arm64 Apple silicon counter's 24 MHz.
            InstKind::ReadCycleCounter { frequency: false } => Some(self.steps as Bits),
            InstKind::ReadCycleCounter { frequency: true } => Some(24_000_000),
            // A fresh stack object, released when the calling function returns.
            InstKind::Alloca { size, .. } => Some(self.heap.push_object(vals.s(*size) as usize)?),
            InstKind::LocalGet(_)
            | InstKind::LocalSet(..)
            | InstKind::Call { .. }
            | InstKind::CallResult { .. }
            | InstKind::VBin { .. }
            | InstKind::VUn { .. }
            | InstKind::VCmp { .. }
            | InstKind::VSplat { .. }
            | InstKind::VInsert { .. }
            | InstKind::VSelect { .. } => unreachable!("handled by `exec`"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoHost;
    impl Host for NoHost {
        fn call_extern(&mut self, _: &str, _: &[(Ty, Bits)], _: usize, _: &Memory<'_>) -> Result<Option<Bits>, Stop> {
            Err(Stop::Error("no externs".into()))
        }
    }

    /// `f(n) = n == 0 ? 0 : 1 + f(n - 1)` called as `f(depth)`.
    fn recursion_module(depth: u64) -> crate::verify::Verified {
        let sig = Sig::simple(vec![AbiParam::new(Ty::I64)], Some(AbiParam::new(Ty::I64)), CallConv::C);
        let mut b = FuncBuilder::new("f".into(), sig.clone(), Linkage::Local);
        let n = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
        let zero = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
        let c = b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: n, b: zero }, Ty::I8);
        let (base, rec) = (b.new_block(), b.new_block());
        b.terminate(Term::Br { cond: c, then_: base, else_: rec });
        b.switch_to(base);
        let z = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
        b.terminate(Term::Ret(Some(z)));
        b.switch_to(rec);
        let n = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
        let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
        let m = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: n, b: one }, Ty::I64);
        let r = b.call_func(FuncId(0), &[m], Some(Ty::I64)).unwrap();
        let s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: r, b: one }, Ty::I64);
        b.terminate(Term::Ret(Some(s)));
        let f = b.finish();
        let mut main = FuncBuilder::new("main".into(), Sig::simple(vec![], Some(AbiParam::new(Ty::I32)), CallConv::C), Linkage::Export);
        let d = main.ins(InstKind::Iconst { ty: Ty::I64, imm: depth }, Ty::I64);
        let r = main.call_func(FuncId(0), &[d], Some(Ty::I64)).unwrap();
        let r = main.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I32, a: r }, Ty::I32);
        main.terminate(Term::Ret(Some(r)));
        let m = Module { name: "rec".into(), funcs: vec![f, main.finish()], externs: vec![], globals: vec![], data: vec![], statics: vec![], sigs: vec![] };
        crate::verify::verify(m).unwrap()
    }

    #[test]
    fn deepest_recursion_fits_the_stack() {
        let stack = std::env::var("OIR_STACK_PROBE_MIB").ok().and_then(|s| s.parse::<usize>().ok()).map_or(INTERP_STACK, |m| m << 20);
        std::thread::Builder::new()
            .stack_size(stack)
            .spawn(|| {
                // main + f(MAX_DEPTH - 2) .. f(0) is exactly MAX_DEPTH frames.
                let m = recursion_module(MAX_DEPTH as u64 - 2);
                let r = Interpreter::new(&m, NoHost).run_main("main");
                assert_eq!(r, Ok(Outcome::Exit((MAX_DEPTH - 2) as i32)));
                let m = recursion_module(MAX_DEPTH as u64 - 1);
                let r = Interpreter::new(&m, NoHost).run_main("main");
                assert!(matches!(r, Err(ref e) if e.contains("interpreter's limit")), "{r:?}");
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// M7.5 (INVARIANTS §9 item 4): an atomic access at an address not aligned to its size
    /// stops the interpreter; aligned ones run.
    #[test]
    fn misaligned_atomics_are_refused() {
        let run = |offset: u64| {
            let mut main = FuncBuilder::new("main".into(), Sig::simple(vec![], Some(AbiParam::new(Ty::I32)), CallConv::C), Linkage::Export);
            let sl = main.new_slot(16, 8);
            let base = main.ins(InstKind::SlotAddr(sl), Ty::Ptr);
            let p = main.ins(InstKind::PtrAdd { ptr: base, idx: None, scale: 1, off: offset as i32 }, Ty::Ptr);
            let z = main.ins(InstKind::Iconst { ty: Ty::I32, imm: 0 }, Ty::I32);
            main.ins_void(InstKind::AtomicStore { ty: Ty::I32, ptr: p, val: z, order: AtomicOrder::SeqCst });
            let v = main.ins(InstKind::AtomicLoad { ty: Ty::I32, ptr: p, order: AtomicOrder::SeqCst }, Ty::I32);
            main.terminate(Term::Ret(Some(v)));
            let m = Module { name: "atomic".into(), funcs: vec![main.finish()], externs: vec![], globals: vec![], data: vec![], statics: vec![], sigs: vec![] };
            let m = crate::verify::verify(m).unwrap();
            Interpreter::new(&m, NoHost).run_main("main")
        };
        assert_eq!(run(4), Ok(Outcome::Exit(0)));
        assert!(matches!(run(2), Err(ref e) if e.contains("misaligned atomic access of i32")), "{:?}", run(2));
    }

    #[test]
    fn division_semantics() {
        assert_eq!(eval_bin(BinOp::SDiv, Ty::I32, 0x8000_0000, 0xffff_ffff), Ok(0x8000_0000));
        assert_eq!(eval_bin(BinOp::SRem, Ty::I32, 0x8000_0000, 0xffff_ffff), Ok(0));
        assert_eq!(eval_bin(BinOp::SDiv, Ty::I8, 0xf9, 2), Ok(0xfd)); // -7 / 2 == -3
        assert_eq!(eval_bin(BinOp::UDiv, Ty::I64, 1, 0), Err(TrapKind::DivisionByZero));
    }

    #[test]
    fn shift_semantics() {
        assert_eq!(eval_bin(BinOp::Shl, Ty::I32, 1, 31), Ok(0x8000_0000));
        assert_eq!(eval_bin(BinOp::Shl, Ty::I32, 1, 32), Ok(0));
        assert_eq!(eval_bin(BinOp::AShr, Ty::I32, 0xffff_fff8, 1), Ok(0xffff_fffc));
        assert_eq!(eval_bin(BinOp::AShr, Ty::I32, 0xffff_fff8, 40), Ok(0xffff_ffff));
        assert_eq!(eval_bin(BinOp::LShr, Ty::I8, 0x80, 8), Ok(0));
    }

    #[test]
    fn float_to_int_matches_observed_reference() {
        // i32(1e20) == -1 and i32(-1e20) == 0 with the official compiler at -o:none.
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, 1e20f64.to_bits()), 0xffff_ffff);
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, (-1e20f64).to_bits()), 0);
        assert_eq!(eval_cast(CastOp::FToUInt, Ty::F64, Ty::I8, 300f64.to_bits()), 44);
        assert_eq!(eval_cast(CastOp::FToUInt, Ty::F64, Ty::I8, (-5f64).to_bits()), 0);
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, f64::NAN.to_bits()), 0);
        // f64 4e9 -> i32 is -294967296 (64-bit saturation, then truncation) ...
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, 4e9f64.to_bits()), (-294967296i32) as u32 as u64);
        // ... but f32 4e9 -> i32 saturates at 32 bits, and -> i8 truncates that.
        let f = 4e9f32.to_bits() as u64; // F32 values are held as their f32 bit pattern
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F32, Ty::I32, f), 0x7fff_ffff);
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F32, Ty::I8, f), 0xff);
    }
}
