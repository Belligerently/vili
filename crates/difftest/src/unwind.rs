//! `difftest unwind`: checks the unwind information of every backend with the system
//! unwinder (libunwind, which reads `__unwind_info` that ld builds from each object's
//! `__compact_unwind`).
//!
//! An assembly driver sets x19–x28 and d8–d15 to known values and calls an exported Odin
//! procedure. Odin code keeps many integer and float values live across calls (so the
//! backend saves callee-saved registers) and finally calls a C probe that walks the stack
//! with `unw_step`. When it reaches the driver's frame (identified by return address) it
//! reads x19–x28 and d8–d15 as the unwinder recovered them: wrong unwind encodings or
//! save slots show up as wrong values. The driver also checks, after the call returns,
//! that every callee-saved register was preserved by the generated epilogues.

use crate::Env;
use std::process::Command;

const DRIVER_S: &str = r#"
.text
.globl _driver
.p2align 2
_driver:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    stp x19, x20, [sp, #-16]!
    stp x21, x22, [sp, #-16]!
    stp x23, x24, [sp, #-16]!
    stp x25, x26, [sp, #-16]!
    stp x27, x28, [sp, #-16]!
    stp d8, d9, [sp, #-16]!
    stp d10, d11, [sp, #-16]!
    stp d12, d13, [sp, #-16]!
    stp d14, d15, [sp, #-16]!
    mov x19, #0x513
    mov x20, #0x514
    mov x21, #0x515
    mov x22, #0x516
    mov x23, #0x517
    mov x24, #0x518
    mov x25, #0x519
    mov x26, #0x51a
    mov x27, #0x51b
    mov x28, #0x51c
    mov x9, #0x608
    fmov d8, x9
    mov x9, #0x609
    fmov d9, x9
    mov x9, #0x60a
    fmov d10, x9
    mov x9, #0x60b
    fmov d11, x9
    mov x9, #0x60c
    fmov d12, x9
    mov x9, #0x60d
    fmov d13, x9
    mov x9, #0x60e
    fmov d14, x9
    mov x9, #0x60f
    fmov d15, x9
    bl _odin_entry
.globl _driver_ret
_driver_ret:
    mov x9, #0
    cmp x19, #0x513
    cinc x9, x9, ne
    cmp x20, #0x514
    cinc x9, x9, ne
    cmp x21, #0x515
    cinc x9, x9, ne
    cmp x22, #0x516
    cinc x9, x9, ne
    cmp x23, #0x517
    cinc x9, x9, ne
    cmp x24, #0x518
    cinc x9, x9, ne
    cmp x25, #0x519
    cinc x9, x9, ne
    cmp x26, #0x51a
    cinc x9, x9, ne
    cmp x27, #0x51b
    cinc x9, x9, ne
    cmp x28, #0x51c
    cinc x9, x9, ne
    fmov x10, d8
    cmp x10, #0x608
    cinc x9, x9, ne
    fmov x10, d9
    cmp x10, #0x609
    cinc x9, x9, ne
    fmov x10, d10
    cmp x10, #0x60a
    cinc x9, x9, ne
    fmov x10, d11
    cmp x10, #0x60b
    cinc x9, x9, ne
    fmov x10, d12
    cmp x10, #0x60c
    cinc x9, x9, ne
    fmov x10, d13
    cmp x10, #0x60d
    cinc x9, x9, ne
    fmov x10, d14
    cmp x10, #0x60e
    cinc x9, x9, ne
    fmov x10, d15
    cmp x10, #0x60f
    cinc x9, x9, ne
    adrp x10, _driver_errors@PAGE
    str x9, [x10, _driver_errors@PAGEOFF]
    ldp d14, d15, [sp], #16
    ldp d12, d13, [sp], #16
    ldp d10, d11, [sp], #16
    ldp d8, d9, [sp], #16
    ldp x27, x28, [sp], #16
    ldp x25, x26, [sp], #16
    ldp x23, x24, [sp], #16
    ldp x21, x22, [sp], #16
    ldp x19, x20, [sp], #16
    ldp x29, x30, [sp], #16
    ret
.data
.globl _driver_errors
.p2align 3
_driver_errors:
    .quad 0
"#;

const PROBE_C: &str = r#"#include <libunwind.h>
#include <stdio.h>
#include <string.h>
extern char driver_ret[];
extern long driver_errors;
static int frames = -1;
static long bad = 0;
void probe(long marker) {
    (void)marker;
    unw_context_t ctx; unw_cursor_t cur;
    unw_getcontext(&ctx); unw_init_local(&cur, &ctx);
    int n = 0, more = 1;
    /* The driver has no unwind info of its own, so the step that lands on its frame returns
       UNW_STEP_END; the registers are restored by then, so every step's frame is checked. */
    while (more && n < 64) {
        more = unw_step(&cur) > 0;
        n++;
        unw_word_t ip; unw_get_reg(&cur, UNW_REG_IP, &ip);
        if (ip == (unw_word_t)driver_ret) {
            for (int i = 19; i <= 28; i++) {
                unw_word_t r; unw_get_reg(&cur, UNW_AARCH64_X19 + (i - 19), &r);
                if (r != (unw_word_t)(0x500 + i)) { printf("x%d recovered as %lx\n", i, (unsigned long)r); bad++; }
            }
            for (int i = 8; i <= 15; i++) {
                unw_fpreg_t d; unw_get_fpreg(&cur, UNW_AARCH64_V8 + (i - 8), &d);
                unsigned long b; memcpy(&b, &d, 8);
                if (b != (unsigned long)(0x600 + i)) { printf("d%d recovered as %lx\n", i, b); bad++; }
            }
            frames = n;
            return;
        }
    }
}
int report(void) {
    printf("unwind: driver frame reached after %d steps, %ld wrong recovered registers, %ld clobbered callee-saved registers\n", frames, bad, driver_errors);
    return (frames > 0 && bad == 0 && driver_errors == 0) ? 0 : 1;
}
"#;

const PROG: &str = r#"package main

foreign import libc "system:System"
foreign import drv "unwind_driver.o"
foreign import prb "unwind_probe.o"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	exit :: proc "c" (code: i32) ---
}
foreign drv {
	driver :: proc "c" (a: i64) -> i64 ---
}
foreign prb {
	probe :: proc "c" (x: i64) ---
	report :: proc "c" () -> i32 ---
}

leaf :: proc "c" (a, b, c: i64) -> i64 {
	p := a + b
	q := b * c
	s := f64(q) / 3.0
	t := s * 2.0
	u := f64(p) - 0.5
	probe(p)
	return p + q + i64(s + t + u)
}

middle :: proc "c" (a: i64) -> i64 {
	m1 := a * 5
	m2 := a + 9
	m3 := m1 ~ m2
	fx := f64(m1) * 0.75
	fy := fx + f64(m3)
	r := leaf(a, m1, m2)
	return r + m1 + m2 + m3 + i64(fx + fy)
}

@(export)
odin_entry :: proc "c" (a: i64) -> i64 {
	b := a * 3
	c := a + 11
	d := a * a
	e := b - c
	f := d + 2
	g := a ~ 77
	h := b * c
	k := h - d
	x := f64(a) * 1.5
	y := f64(b) + 0.25
	z := x * y
	w := z - x
	v := w * 0.5
	r := middle(a)
	return b + c + d + e + f + g + h + k + i64(x + y + z + w + v) + r
}

main :: proc() {
	r := driver(5)
	printf("result %lld\n", r)
	exit(report())
}
"#;

/// Backends known to emit no unwind information (reported, not counted as failures): the
/// temporary Cranelift backend writes objects without `__compact_unwind` or `__eh_frame`
/// (M1 configuration), so the system unwinder cannot step through its frames.
const NO_UNWIND_INFO: &[&str] = &["cranelift"];

pub fn run(env: &Env) -> bool {
    let dir = env.work.join("unwind");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("unwind_driver.s"), DRIVER_S).unwrap();
    std::fs::write(dir.join("unwind_probe.c"), PROBE_C).unwrap();
    std::fs::write(dir.join("unwind.odin"), PROG).unwrap();
    let cc = |args: &[&str]| Command::new("clang").current_dir(&dir).args(args).status().map(|s| s.success()).unwrap_or(false);
    if !cc(&["-c", "-arch", "arm64", "unwind_driver.s", "-o", "unwind_driver.o"])
        || !cc(&["-O1", "-c", "-arch", "arm64", "unwind_probe.c", "-o", "unwind_probe.o"])
    {
        println!("FAIL unwind: cannot build the driver/probe");
        return false;
    }
    let mut ok = true;
    let mut results = Vec::new();
    for b in &env.backends {
        let exe = dir.join(format!("unwind.{b}"));
        let st = Command::new(&env.vili).arg("build").arg(dir.join("unwind.odin")).arg("-o").arg(&exe).args(["--backend", b, "--subset"]).output().unwrap();
        if !st.status.success() {
            println!("FAIL unwind ({b}): build failed: {}", String::from_utf8_lossy(&st.stderr));
            ok = false;
            continue;
        }
        let out = Command::new(&exe).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let known = NO_UNWIND_INFO.contains(&b.as_str());
        let status = match (out.status.success(), known) {
            (true, _) => "ok",
            (false, true) => "known limitation (no unwind info emitted)",
            (false, false) => "FAIL",
        };
        if !out.status.success() && !known {
            ok = false;
        }
        println!("{status} unwind ({b}): {}", text.trim().replace('\n', " | "));
        results.push(text.lines().next().unwrap_or("").to_string());
    }
    if results.windows(2).any(|w| w[0] != w[1]) {
        println!("FAIL unwind: backends computed different results");
        ok = false;
    }
    println!("== unwind ({} backends): {}", env.backends.len(), if ok { "passed" } else { "FAILED" });
    ok
}
