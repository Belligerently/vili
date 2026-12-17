package main

// M5.5 (audit A-07): type information of procedure types whose parameter tuple of one has
// the same typeid as the result tuple of another (`proc(x: int) -> int`'s results and
// `proc(int) -> int`'s parameters are both `(:int)`): every tuple keeps its record.

import "core:fmt"

sq :: proc(x: int) -> int { return x * x }
nn :: proc(int) -> int { return 1 }
two :: proc(a: int, b: f32) -> (int, f32) { return a, b }
named :: proc(n: int) -> (r: int, ok: bool) { return n, true }
none :: proc(s: string) {}
same :: proc(int, f32) -> (int, f32) { return 0, 0 }

main :: proc() {
	f: proc(int) -> int = sq
	a: any = f
	b: any = nn
	fmt.println(a.id, b.id, typeid_of(type_of(sq)))
	fmt.printf("%T %T %T\n", sq, f, nn)
	fmt.println(typeid_of(type_of(two)), typeid_of(type_of(named)), typeid_of(type_of(none)), typeid_of(type_of(same)))
	g: proc(int, f32) -> (int, f32) = two
	fmt.printf("%T %T\n", g, named)
}
