package main

// M5: names of polymorphic record instances in type info (`R($T=u8, $N=2, ...)`, upstream
// `write_type_to_string` of the parameter tuple, with exact constant text), enum-typed
// record parameters given by implicit selector, `..$T` variadic inference, and
// `proc(T) -> $U` patterns.

import "core:fmt"

Col :: enum { Red, Green }
R :: struct($T: typeid, $N: int, $S: string, $B: bool, $C: Col, $F: f64, $Q: rune) { x: [N]T }
U :: union($T: typeid) { T, string }
Fixed :: struct($N: int) { data: [N]u8 }

max_of :: proc(xs: ..$T) -> T where T == int || T == f64 {
	m := xs[0]
	for x in xs[1:] { if x > m { m = x } }
	return m
}
map_slice :: proc(xs: []$T, f: proc(T) -> $U) -> [dynamic]U {
	out: [dynamic]U
	for x in xs { append(&out, f(x)) }
	return out
}
first_of :: proc(xs: ..$T) -> T { return xs[0] }

main :: proc() {
	r: R(u8, 2, "hi", true, .Green, 1.5, 'x')
	fmt.println(typeid_of(type_of(r)), r)
	fmt.println(typeid_of(U([]int)), typeid_of(Maybe(^int)), typeid_of(R(R(int, 1, "", false, .Red, 0, 'a'), 0, "a\"b", false, .Red, -2, '\n')))
	fmt.printf("%T %v\n", r, typeid_of(map[string]Maybe(int)))
	long: R(int, 1, "a rather long string parameter, over thirty-six characters", false, .Red, 0.1, 0)
	fmt.printf("%T\n", long)
	f: Fixed(3)
	fmt.println(size_of(f), f, typeid_of(Fixed(3)))
	fmt.println(max_of(3, 9, 4), max_of(1.5, -2.0), first_of("a", "b"))
	ns := []int{4, 5}
	fmt.println(first_of(..ns))
	sq := map_slice([]int{1, 2, 3}, proc(x: int) -> f64 { return f64(x) * 1.5 })
	defer delete(sq)
	ss := map_slice([]f64{0.5}, proc(x: f64) -> string { return x > 0 ? "pos" : "neg" })
	defer delete(ss)
	fmt.println(sq, ss)
}
