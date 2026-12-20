//! The libc host used by `vili interp`: implements the foreign procedures the M1 subset
//! programs call (`printf`, `puts`, `putchar`, `exit`) on top of the real C library so
//! output is buffered exactly as in a compiled program. Any other foreign procedure is
//! reported as an interpreter limitation, never silently ignored.
//!
//! Variadic arguments are handed to `snprintf` in the way Apple arm64 passes them (one
//! 8-byte slot each): an integer conversion reads the slot as an integer and a float
//! conversion as a double, whatever the OIR type of the argument was.

use crate::sys::{self, FmtArg};
use oir::Ty;
use oir::interp::{Bits, Host, Memory, Stop};

pub struct LibcHost;

fn slot_int(ty: Ty, bits: Bits) -> i64 {
    match ty {
        // Narrow variadic integers were promoted to i32; native code sign-extends them
        // into their 8-byte stack slot.
        Ty::I32 => bits as u32 as i32 as i64,
        _ => bits as i64,
    }
}

impl LibcHost {
    fn printf(&mut self, args: &[(Ty, Bits)], fixed: usize, mem: &Memory<'_>) -> Result<Option<Bits>, Stop> {
        let fmt = mem.read_cstr(args[0].1).ok_or_else(|| Stop::Error("printf: format is not a string constant".into()))?;
        let mut next = fixed;
        let mut take = |what: &str| -> Result<(Ty, Bits), Stop> {
            let a = args.get(next).copied().ok_or_else(|| Stop::Error(format!("printf: missing argument for {what}")))?;
            next += 1;
            Ok(a)
        };
        let mut out: Vec<u8> = Vec::new();
        let mut i = 0;
        while i < fmt.len() {
            if fmt[i] != b'%' {
                out.push(fmt[i]);
                i += 1;
                continue;
            }
            let start = i;
            i += 1;
            let mut stars = Vec::new();
            while i < fmt.len() && b"-+ #0'".contains(&fmt[i]) {
                i += 1;
            }
            let mut field = |i: &mut usize, stars: &mut Vec<i32>| -> Result<(), Stop> {
                if *i < fmt.len() && fmt[*i] == b'*' {
                    let (t, b) = take("'*'")?;
                    stars.push(slot_int(t, b) as i32);
                    *i += 1;
                } else {
                    while *i < fmt.len() && fmt[*i].is_ascii_digit() {
                        *i += 1;
                    }
                }
                Ok(())
            };
            field(&mut i, &mut stars)?;
            if i < fmt.len() && fmt[i] == b'.' {
                i += 1;
                field(&mut i, &mut stars)?;
            }
            while i < fmt.len() && b"hljztLq".contains(&fmt[i]) {
                i += 1;
            }
            let Some(&conv) = fmt.get(i) else {
                return Err(Stop::Error("printf: incomplete conversion specification".into()));
            };
            i += 1;
            let spec = sys::cstring(fmt[start..i].to_vec());
            match conv {
                b'%' => out.push(b'%'),
                b'd' | b'i' | b'o' | b'u' | b'x' | b'X' | b'c' | b'p' => {
                    let (t, b) = take("an integer conversion")?;
                    out.extend(sys::format_one(&spec, &stars, FmtArg::Int(slot_int(t, b))));
                }
                b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                    let (_, b) = take("a float conversion")?;
                    out.extend(sys::format_one(&spec, &stars, FmtArg::Float(f64::from_bits(b))));
                }
                b's' => {
                    let (_, b) = take("%s")?;
                    let s = if b == 0 {
                        None
                    } else {
                        Some(sys::cstring(mem.read_cstr(b).ok_or_else(|| Stop::Error("printf: %s argument is not a string constant".into()))?))
                    };
                    out.extend(sys::format_one(&spec, &stars, FmtArg::Str(s.as_deref())));
                }
                other => return Err(Stop::Error(format!("printf: conversion '%{}' is not supported by the interpreter", other as char))),
            }
        }
        sys::stdout_write(&out);
        Ok(Some(out.len() as u32 as Bits))
    }
}

impl Host for LibcHost {
    fn call_extern(&mut self, name: &str, args: &[(Ty, Bits)], fixed: usize, mem: &Memory<'_>) -> Result<Option<Bits>, Stop> {
        match name {
            "printf" => self.printf(args, fixed, mem),
            "puts" => {
                let s = mem.read_cstr(args[0].1).ok_or_else(|| Stop::Error("puts: argument is not a string constant".into()))?;
                Ok(Some(sys::c_puts(&sys::cstring(s)) as u32 as Bits))
            }
            "strlen" => {
                let s = mem.read_cstr(args[0].1).ok_or_else(|| Stop::Error("strlen: argument is not a valid string".into()))?;
                Ok(Some(s.len() as Bits))
            }
            // M7.5: `simd_approx_recip_sqrt` of `f64` lanes calls `fma`.
            "fma" => Ok(Some(f64::from_bits(args[0].1).mul_add(f64::from_bits(args[1].1), f64::from_bits(args[2].1)).to_bits())),
            "putchar" => Ok(Some(sys::c_putchar(args[0].1 as u32 as i32) as u32 as Bits)),
            "exit" => Err(Stop::Exit(args[0].1 as u32 as i32)),
            // `fflush(NULL)` flushes every stream; the interpreter has no `FILE *` values.
            "fflush" if args[0].1 == 0 => {
                sys::c_flush_stdout();
                Ok(Some(0))
            }
            other => Err(Stop::Error(format!("the interpreter cannot call foreign procedure '{other}'"))),
        }
    }
}
