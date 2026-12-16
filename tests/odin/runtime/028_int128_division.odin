package main

// M5: 128-bit division, remainder (`%`, `%%`) and float conversions call the runtime's
// compiler-rt procedures (moved from tests/odin/unsupported/026_int128_division.odin).

import "base:runtime"

pr :: proc(v: u128) {
	runtime.print_u64(u64(v >> 64)); runtime.print_string(" "); runtime.print_u64(u64(v)); runtime.print_string("\n")
}

main :: proc() {
	a: u128 = 1 << 100
	b: u128 = 3
	pr(a / b)
	pr(a % b)
	x: i128 = -(1 << 90) - 7
	y: i128 = 1 << 40 + 3
	pr(transmute(u128)(x / y))
	pr(transmute(u128)(x % y))
	pr(transmute(u128)(x %% y))
	pr(u128(a) %% b)
	f := f64(a)
	runtime.print_u64(transmute(u64)f); runtime.print_string("\n")
	g := f64(x)
	runtime.print_u64(transmute(u64)g); runtime.print_string("\n")
	pr(u128(1.5e30))
	pr(transmute(u128)i128(-2.75e20))
	h := f32(1e20)
	pr(u128(h))
}
