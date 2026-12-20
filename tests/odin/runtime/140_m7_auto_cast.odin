// M7 (odin-http server.odin): auto_cast converts to the type the context expects (call arguments, declarations, assignments, compound literal elements, binary operands given the outer hint) by the explicit-cast rules, and is the operand itself without one.
package main

import "core:fmt"

Arena :: struct { used: int }

destroy :: proc(a: ^Arena) { fmt.println("destroy", a.used) }
take_i8 :: proc(x: i8) -> i8 { return x }
take_f :: proc(x: f32, y: u16) -> f32 { return x + f32(y) }

Holder :: struct { data: rawptr, n: u32 }

main :: proc() {
	a := Arena{42}
	h := Holder{&a, 7}
	destroy(auto_cast h.data)
	big := 300
	fmt.println(take_i8(auto_cast big))
	fmt.println(take_f(auto_cast big, auto_cast h.n))
	x: u8 = auto_cast big
	y: f64
	y = auto_cast h.n
	fmt.println(x, y)
	z := auto_cast h.n
	fmt.println(z, typeid_of(type_of(z)))
	r: i16 = 3 + auto_cast h.n
	fmt.println(r)
	arr := [3]i64{auto_cast h.n, auto_cast big, 1}
	fmt.println(arr)
	p := (^Arena)(auto_cast h.data)
	fmt.println(p.used)
}
