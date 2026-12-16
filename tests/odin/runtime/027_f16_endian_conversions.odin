package main

// M5: conversions of f16, endian-specific, complex and quaternion values (lowered through
// the runtime's f16 helpers and byte swaps).

import "base:runtime"

show_f :: proc(x: f64) {
	runtime.print_i64(i64(x * 1000)); runtime.print_string("\n")
}

main :: proc() {
	h: f16 = 3.25
	show_f(f64(h))
	f := f32(2.5)
	h = f16(f)
	show_f(f64(h))
	d := 1.0 / 3.0
	h = f16(d)
	runtime.print_u64(u64(transmute(u16)h)); runtime.print_string("\n")
	n := 70000
	h = f16(n)
	runtime.print_u64(u64(transmute(u16)h)); runtime.print_string("\n")
	m: f16 = -7.75
	k := int(m)
	runtime.print_int(k); runtime.print_string("\n")

	be: u32be = 0x11223344
	le: u32le = 0x11223344
	runtime.print_u64(u64(transmute(u32)be)); runtime.print_string("\n")
	runtime.print_u64(u64(be)); runtime.print_string("\n")
	runtime.print_u64(u64(transmute(u32)le)); runtime.print_string("\n")
	s: i16be = -2
	runtime.print_i64(i64(s)); runtime.print_string("\n")
	fb: f64be = 1.5
	runtime.print_u64(transmute(u64)fb); runtime.print_string("\n")
	show_f(f64(fb))
	w: u128be = 1 << 100 | 5
	runtime.print_u64(u64(u128(w) >> 64)); runtime.print_string("\n")
	runtime.print_u64(u64(w)); runtime.print_string("\n")

	c: complex64 = complex64(1.25)
	c128 := complex128(c)
	show_f(real(c128))
	show_f(imag(c128))
	q := quaternion256(c128)
	show_f(real(q)); show_f(imag(q)); show_f(jmag(q)); show_f(kmag(q))
	c32 := complex32(c)
	show_f(f64(real(c32)))
	runtime.print_int(size_of(complex32)); runtime.print_int(align_of(complex128)); runtime.print_int(size_of(quaternion256)); runtime.print_int(align_of(quaternion256))
	runtime.print_string("\n")
}
