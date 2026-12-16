package main

// M5: hexadecimal float literals keep their exact bits, signalling NaNs included, and
// narrowing keeps a NaN's payload (as the official compiler's constants do).

import "base:runtime"

SNAN_F16 :: 0h7C01
SNAN_F32 :: 0h7F80_0001
SNAN_F64 :: 0h7FF0_0000_0000_0001

main :: proc() {
	a := f16(SNAN_F16)
	b := f32(SNAN_F32)
	c := f64(SNAN_F64)
	d := f32(SNAN_F16)
	e := f16(0h7E01)
	runtime.print_u64(u64(transmute(u16)a)); runtime.print_string("\n")
	runtime.print_u64(u64(transmute(u32)b)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)c); runtime.print_string("\n")
	runtime.print_u64(u64(transmute(u32)d)); runtime.print_string("\n")
	runtime.print_u64(u64(transmute(u16)e)); runtime.print_string("\n")
	x: f16 = 1.5
	y: f16 = 65504
	z: f16 = 0.1
	runtime.print_u64(u64(transmute(u16)x)); runtime.print_string("\n")
	runtime.print_u64(u64(transmute(u16)y)); runtime.print_string("\n")
	runtime.print_u64(u64(transmute(u16)z)); runtime.print_string("\n")
}
