// M3B probe: a small (<= 8 bytes) non-HFA aggregate passed on the stack to a proc "c".
package probe

S1 :: struct { a: i8 }
S4 :: struct { a: u8, b: i16 }

foreign import c "probe_c.o"
foreign c {
	take :: proc "c" (a0, a1, a2, a3, a4, a5, a6, a7: i64, p: i8, s: S1, q: i8, t: S4) -> i64 ---
}

@(export)
call :: proc "c" () -> i64 {
	return take(0, 1, 2, 3, 4, 5, 6, 7, 8, S1{9}, 10, S4{11, 12})
}
