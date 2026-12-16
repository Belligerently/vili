package main

// M5: constants declared in a `when` inside a procedure body are visible to the block's
// later constants (upstream collects the chosen branch's declarations first; core:slice
// radix sort), and `type_integer_to_unsigned/_signed`, `type_is_rune`.

import "base:intrinsics"
import "base:runtime"

flip :: proc(x: $E) -> u64 {
	when intrinsics.type_is_unsigned(E) {
		K :: E
	} else when intrinsics.type_is_rune(E) {
		K :: u32
	} else {
		K :: intrinsics.type_integer_to_unsigned(E)
	}
	SIGN :: K(0) when intrinsics.type_is_unsigned(E) else K(1) << (8*size_of(K) - 1)
	return u64(K(x) ~ SIGN)
}

show :: proc(n: u64) { runtime.print_u64(n); runtime.print_string(" ") }
Id :: distinct i16

main :: proc() {
	show(flip(i8(-1))); show(flip(i8(5))); show(flip(u16(5))); show(flip(i64(-2)))
	show(flip('a')); show(flip(Id(-3)))
	runtime.print_string("\n")
	runtime.print_int(size_of(intrinsics.type_integer_to_unsigned(i16le))); runtime.print_string(" ")
	runtime.print_string(intrinsics.type_is_unsigned(intrinsics.type_integer_to_unsigned(int)) ? "u " : "s ")
	runtime.print_string(intrinsics.type_is_rune(rune) ? "r " : "- ")
	runtime.print_string(intrinsics.type_is_rune(i32) ? "r " : "- ")
	runtime.print_string(intrinsics.type_is_endian_little(intrinsics.type_integer_to_signed(u32le)) ? "le\n" : "?\n")
}
