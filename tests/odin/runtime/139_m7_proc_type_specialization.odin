// M7 (odin-http nbio.send_poly): a polymorphic parameter specialized by a procedure type naming an earlier binding, `cb: $C/proc(op: ^Op, p: T)`, matched whatever the argument's parameter names (procedure literals included).
package main

import "core:fmt"

Op :: struct { n: int }
Conn :: struct { name: string }

call :: proc(p: $T, cb: $C/proc(op: ^Op, p: T)) -> int {
	op := Op{5}
	cb(&op, p)
	return size_of(C)
}

on_sent :: proc(op: ^Op, c: ^Conn) { fmt.println("sent", op.n, c.name) }
on_int :: proc(o: ^Op, x: int) { fmt.println("int", o.n + x) }

main :: proc() {
	c := Conn{"conn"}
	fmt.println(call(&c, on_sent))
	fmt.println(call(7, on_int))
	fmt.println(call(8, proc(o: ^Op, y: int) { fmt.println("lit", o.n * y) }))
}
