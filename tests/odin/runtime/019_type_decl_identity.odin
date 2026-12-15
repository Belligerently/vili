// Which type declarations are new named types (struct/union/enum/proc/bit_field literals,
// distinct) and which are aliases (bit_set, pointer, array, ...): typeids, type switch, type info.
package main

import "base:runtime"

Color :: enum u8 { Red, Green, Blue }
Colors :: bit_set[Color]
Op :: proc(int, int) -> int
Arr :: [3]int
P :: ^int
S :: struct { a: int }
E2 :: enum { X = 1, Y = X + 2 }

add :: proc(a, b: int) -> int { return a + b }

show :: proc(name: string, same: bool, t: typeid) {
	runtime.print_string(name)
	runtime.print_string(" ")
	runtime.print_string(same ? "same " : "different ")
	runtime.print_type(type_info_of(t))
	runtime.print_string("\n")
}

main :: proc() {
	show("Colors", typeid_of(Colors) == typeid_of(bit_set[Color]), Colors)
	show("Op", typeid_of(Op) == typeid_of(proc(int, int) -> int), Op)
	show("Arr", typeid_of(Arr) == typeid_of([3]int), Arr)
	show("P", typeid_of(P) == typeid_of(^int), P)
	show("S", typeid_of(S) == typeid_of(struct { a: int }), S)
	cs: Colors = {.Red, .Blue}
	a: any = cs
	switch v in a {
	case bit_set[Color]: runtime.print_string("case bit_set[Color]\n")
	case: runtime.print_string("default\n")
	}
	o: Op = add
	b: any = o
	switch v in b {
	case proc(int, int) -> int: runtime.print_string("case proc\n")
	case: runtime.print_string("default\n")
	}
	runtime.print_int(int(E2.Y)); runtime.print_string("\n")
	runtime.print_type(type_info_of(type_of(E2.X))); runtime.print_string("\n")
}
