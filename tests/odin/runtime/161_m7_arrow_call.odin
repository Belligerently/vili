// M7 (ols '->' calls in core:encoding/cbor and server code): 'x->f(args)' calls the procedure field 'f' with 'x', 'x^' or '&x' as its first argument, as the parameter wants, evaluating 'x' once.
package main

import "core:fmt"

Obj :: struct {
	n: int,
	bump: proc(self: ^Obj, by: int) -> int,
	show: proc(self: Obj) -> string,
	vt: ^VTable,
}

VTable :: struct {
	get: proc(o: ^Obj) -> int,
}

calls := 0

bump_impl :: proc(self: ^Obj, by: int) -> int {
	self.n += by
	return self.n
}
show_impl :: proc(self: Obj) -> string {
	return fmt.tprintf("Obj(%d)", self.n)
}
get_impl :: proc(o: ^Obj) -> int { return o.n * 10 }

next :: proc(o: ^Obj) -> ^Obj {
	calls += 1
	return o
}

main :: proc() {
	vt := VTable{get_impl}
	o := Obj{n = 1, bump = bump_impl, show = show_impl, vt = &vt}
	fmt.println(o->bump(5))   // &o
	p := &o
	fmt.println(p->bump(2))   // p
	fmt.println(p->show())    // p^
	fmt.println(o->show())    // o
	fmt.println(next(p)->bump(1), calls) // next evaluated once

}
