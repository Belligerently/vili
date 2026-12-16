package main

// M5 regression (MC-1): integer -> boolean conversions test `!= 0` (upstream
// `lb_emit_conv`); they used to truncate (`bool(256)` was false). Also every boolean type
// to and from integers.

import "base:runtime"

p :: proc(b: bool) { runtime.print_string("1 " if b else "0 ") }

main :: proc() {
	x := 256
	y := -1
	z := 0
	p(bool(x)); p(bool(y)); p(bool(z))
	p(bool(u8(x))) // u8(256) == 0
	b16v := b16(x)
	w := i64(1) << 33 // a run-time value: a constant integer is not a boolean
	b32v := b32(w)
	p(bool(b16v)); p(bool(b32v))
	n := 7
	bb := b8(n)
	runtime.print_int(int(bb)); runtime.print_string(" ")
	runtime.print_int(int(b64(n))); runtime.print_string(" ")
	runtime.print_int(int(true)); runtime.print_string(" ")
	// Typed boolean constants convert between boolean types and to integers.
	B :: b8(true)
	p(bool(b16(B))); runtime.print_int(int(i32(B))); runtime.print_string("\n")
}
