package main

// M5: procedure types differing only in parameter names are identical (assignable,
// comparable) but have distinct typeids, as upstream (`are_types_identical` ignores tuple
// names; canonical names and typeids include them).

import "base:runtime"

P1 :: proc(a: int) -> int
P2 :: proc(b: int) -> int

add1 :: proc(x: int) -> int { return x + 1 }

main :: proc() {
	f: P1 = add1
	g: P2 = f
	h: proc(c: int) -> int = g
	runtime.print_int(h(41)); runtime.print_string("\n")
	if f == g { runtime.print_string("same value\n") }
	runtime.print_u64(transmute(u64)typeid_of(proc(a: int) -> int)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(proc(b: int) -> int)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(P1)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(type_of(add1))); runtime.print_string("\n")
	if typeid_of(proc(a: int) -> int) != typeid_of(proc(b: int) -> int) { runtime.print_string("distinct typeids\n") }
}
