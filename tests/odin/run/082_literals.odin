// Tests integer and float literal syntaxes: decimal, 0x, 0o, 0b, underscores, exponents, leading/trailing forms.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	printf("hex: %lld %lld %lld %llx\n", 0x10, 0xff, 0xDEAD_BEEF, 0x7FFF_FFFF_FFFF_FFFF)
	printf("oct: %lld %lld %lld\n", 0o17, 0o777, 0o1_000)
	printf("bin: %lld %lld %lld\n", 0b1010, 0b1111_1111, 0b1_0000_0000_0000_0000)
	printf("dec: %lld %lld %lld\n", 1_000_000, 007, 1_2_3)
	a: u64 = 0xFFFF_FFFF_FFFF_FFFF
	b: i8 = -0x80
	c: u16 = 0b1111_0000_1111_0000
	d: i32 = -0o17777777777
	printf("typed: %llu %d %u %d\n", a, b, c, d)
	printf("floats: %f %f %f %f\n", 1.0, 0.5, 1.0e3, 2.5e-2)
	printf("floats: %e %e %f\n", 1.0E10, 6.02214076e23, 1_000.000_1)
	// exponent literals without a decimal point are untyped integers
	n := 1e3
	printf("int exp literals: %lld %lld %lld %lld\n", n / 7, 1E10, 2e0 + 1, 15e17)
	e: f32 = 3e38
	f: f64 = 1.7976931348623157e308
	g: f64 = 4.9e-324
	printf("extremes: %e %e %e\n", e, f, g)
	// integer-valued float literal converts to integers
	i: i32 = 1e5
	j: u8 = 2.0e2
	printf("i=%d j=%u\n", i, j)
	// literal arithmetic mixing bases
	k := 0x10 + 0o10 + 0b10 + 10
	printf("k=%lld\n", k)
	printf("neg: %lld %lld\n", -0x8000_0000_0000_0000, -0b1)
}
