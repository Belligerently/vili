// F2: small (<= 8 bytes, non-HFA) aggregates passed on the stack to a `proc "c"` are placed
// at packed offsets instead of 8-byte slots, so the C callee reads the wrong values.
package main

S1 :: struct { a: i8 }
S4 :: struct { a: u8, b: i16 }

foreign import c "repro_c.o"
foreign c {
	// a0..a7 fill x0-x7; p, s, q and t are passed on the stack.
	take :: proc "c" (a0, a1, a2, a3, a4, a5, a6, a7: i64, p: i8, s: S1, q: i8, t: S4) ---
}

main :: proc() {
	take(0, 1, 2, 3, 4, 5, 6, 7, 8, S1{9}, 10, S4{11, 12})
}
