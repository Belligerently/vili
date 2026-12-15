package main

// ABI probe (M3B-H): compiled by the official compiler to LLVM IR to read the Odin and C
// calling conventions' lowering of multiple results, aggregates and the context pointer.

S1 :: struct { a: i32 }
S2 :: struct { a, b: int }
S3 :: struct { a, b, c: int }
H2 :: struct { x, y: f32 }
H4 :: struct { x, y, z, w: f64 }
M :: struct { a: u8, b: f32 }
Big :: struct { a: [5]int }

@(export) two :: proc(a: int) -> (int, bool) { return a + 1, a > 0 }
@(export) three :: proc(a: int) -> (x: int, y: f32, z: u8) { return a, 1.5, 7 }
@(export) take1 :: proc(s: S1) -> i32 { return s.a }
@(export) take2 :: proc(s: S2) -> int { return s.a + s.b }
@(export) take3 :: proc(s: S3) -> int { return s.a + s.c }
@(export) takeh2 :: proc(h: H2) -> f32 { return h.x + h.y }
@(export) takeh4 :: proc(h: H4) -> f64 { return h.x + h.w }
@(export) takem :: proc(m: M) -> f32 { return m.b }
@(export) ret1 :: proc(a: i32) -> S1 { return {a} }
@(export) ret2 :: proc(a: int) -> S2 { return {a, a} }
@(export) ret3 :: proc(a: int) -> S3 { return {a, a, a} }
@(export) reth2 :: proc(a: f32) -> H2 { return {a, a} }
@(export) reth4 :: proc(a: f64) -> H4 { return {a, a, a, a} }
@(export) retbig :: proc(a: int) -> Big { b: Big; b.a[0] = a; return b }
@(export) multi_agg :: proc(a: int) -> (S3, S2, int) { return {a, a, a}, {a, a}, a }
@(export) str :: proc(s: string) -> int { return len(s) }
@(export) slc :: proc(s: []int) -> []int { return s[1:] }
@(export) arr :: proc(a: [3]int) -> [3]int { return a }

@(export) c_take2 :: proc "c" (s: S2) -> int { return s.a + s.b }
@(export) c_take3 :: proc "c" (s: S3) -> int { return s.a + s.c }
@(export) c_ret3 :: proc "c" (a: int) -> S3 { return {a, a, a} }
@(export) c_two :: proc "c" (a: int) -> (int, bool) { return a + 1, a > 0 }
@(export) c_str :: proc "c" (s: string) -> int { return len(s) }

main :: proc() {}
