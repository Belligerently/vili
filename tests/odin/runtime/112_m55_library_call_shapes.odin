// M5.5 (real-world run 2): call shapes from core:encoding/json, core:encoding/uuid,
// core:encoding/xml and core:math/big that Vili refused. Procedures declared in a `case`
// see each other; `any(v)` boxes; an implicit selector picks a group member by its enum
// parameter; `^T` compares with `[^]T`; an untyped ternary fits a group member's `$T`; a
// member whose `where` clause fails is not chosen.
package main

import "core:fmt"
import "core:encoding/json"
import "base:intrinsics"

P :: struct { a: int, b: string `json:",omitempty"` }

f :: proc(k: int) {
	switch k {
	case 1:
		LIMIT :: 10
		is_small :: proc(v: int) -> bool { return v < LIMIT }
		walk :: proc(n: int) {
			for i in 0..<n {
				if is_small(i * 4) { continue }
				fmt.println("walk", i)
			}
		}
		walk(4)
	}
	v: any = k
	switch x in v {
	case int:
		describe :: proc(x: int) -> string { return "int" }
		show :: proc(x: int) { fmt.println(describe(x), x) }
		show(x)
	}
}

Alg :: enum { A, SHA512 }
h_bytes :: proc(n: int, name: []byte, a: Alg) -> string { return "bytes" }
h_string :: proc(n: int, name: string, a: Alg) -> string { return "string" }
h :: proc { h_bytes, h_string }

Int :: struct { v: int }
from_int :: proc(dest: ^Int, src: $T) where intrinsics.type_is_integer(T) { dest.v = int(src) + 100 }
copy_int :: proc(dest: ^Int, src: ^Int) { dest.v = src.v }
from_f64 :: proc(dest: ^Int, src: f64) { dest.v = -1 }
from_string :: proc(dest: ^Int, src: string) { dest.v = len(src) }
// The template's `where` clause rules it out for a string, as upstream decides (it was chosen
// with `T = string` and then refused).
set :: proc { from_int, copy_int, from_f64, from_string }

main :: proc() {
	f(1)
	data, err := json.marshal(P{1, ""})
	fmt.println(string(data), err)
	delete(data)
	n := 7
	switch x in any(n) {
	case int: fmt.println("any int", x)
	}
	fmt.println(any("s"), any(1.5), any(n) == nil)
	fmt.println(h(1, "", .SHA512), h(1, "x", Alg.A))
	bytes := []u8{1, 2, 3, 4}
	m: [^]u8 = raw_data(bytes)
	p: ^u8 = &bytes[0]
	fmt.println(m == &bytes[0], raw_data(bytes) == &bytes[3], p == m)
	x: Int
	c := true
	set(&x, 1 if c else 0)
	fmt.println(x.v)
	set(&x, "12345")
	fmt.println(x.v)
	s := "ab"
	set(&x, s)
	fmt.println(x.v)
}
