// M5.5 (found by --check-all in core:sys/posix): a comparison is an untyped boolean that
// converts to any boolean type, and an array compared with a scalar broadcasts it
// (that was an internal error).
package main

import "core:fmt"

Flag :: distinct bool
Pair :: struct { ok: b32, n: int }

f :: proc(a, b: int) -> b32 { return a == b }
g :: proc(a: [4]u8) -> b8 { return a == 0 }
h :: proc(a: [2]int) -> b16 { x: b16 = a == {1, 2}; return x }
take :: proc(v: b64, w: Flag) -> int { return 1 if v else 0 + (2 if w else 0) }

main :: proc() {
	x, y := 3, 4
	p := Pair{ok = x < y && !(y < x), n = 7}
	q: b32
	q = x > y || x == 3
	s := 'a' in bit_set['a'..='z']{'a'}
	fmt.println(f(1, 1), g({}), g({0, 1, 0, 0}), h({1, 2}), p, q, take(x != y, x == y), s)
}
