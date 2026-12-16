package main

// M5 regression (MC-6): default values of named results (`-> (hash: u32 = 0, pow: u32 = 1)`)
// were ignored: the results started at zero. Found through core:strings `index` (its
// Rabin-Karp helper), which made `strings.contains` miss substrings of two or more bytes.

import "base:runtime"

Pair :: struct { a, b: int }
Kind :: enum { None, Some, Many }

defaults :: proc(skip: bool) -> (n: int = 7, f: f64 = 2.5, s: string = "dflt", k: Kind = .Many, ok: bool = true, p: ^int = nil) {
	if skip { return }
	n += 1
	return
}

grouped :: proc() -> (x: i32 = 3, y: i32 = 3) { y *= 2; return }

pow_of :: proc "contextless" (e: int) -> (pow: u32 = 1) {
	for _ in 0 ..< e { pow *= 3 }
	return
}

main :: proc() {
	n, f, s, k, ok, p := defaults(true)
	runtime.print_int(n); runtime.print_string(" "); runtime.print_int(int(f * 2)); runtime.print_string(" ")
	runtime.print_string(s); runtime.print_string(" "); runtime.print_int(int(k)); runtime.print_string(" ")
	runtime.print_int(int(ok)); runtime.print_string(" "); runtime.print_int(int(p == nil)); runtime.print_string("\n")
	n2, _, _, _, _, _ := defaults(false)
	x, y := grouped()
	runtime.print_int(n2); runtime.print_string(" "); runtime.print_int(int(x)); runtime.print_string(" "); runtime.print_int(int(y)); runtime.print_string(" ")
	runtime.print_u64(u64(pow_of(0))); runtime.print_string(" "); runtime.print_u64(u64(pow_of(4))); runtime.print_string("\n")
}
