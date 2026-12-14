// Tests constants used in conversions: typed conversions of untyped constants, constant float->int, and conversion-folded constants.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

SMALL :: 100
NEGATIVE :: -5
FLOATY :: 2.75
WHOLE_F :: 64.0

A :: i8(SMALL)
B :: u16(SMALL * 600)
C :: f32(SMALL) / 3
D :: i32(WHOLE_F) * 2
E :: f64(NEGATIVE) * FLOATY
F :: u64(1) << 63
G :: i64(F - 1)
H :: u8(SMALL + 155)
I :: i16(-SMALL * 300)

main :: proc() {
	printf("A=%d B=%u C=%f D=%d E=%f\n", A, B, C, D, E)
	printf("F=%llu G=%lld H=%u I=%d\n", F, G, H, I)
	// conversions applied to constants inside runtime expressions
	x: i32 = 7
	printf("x*i32(FLOATY*4)=%d\n", x * i32(FLOATY * 4))
	y := f64(x) * FLOATY
	printf("y=%f\n", y)
	z := u8(x) + u8(SMALL)
	printf("z=%u\n", z)
	w := i64(x) - i64(F >> 1)
	printf("w=%lld\n", w)
	// cast() with constants
	c1 := cast(u32)SMALL
	c2 := cast(f32)NEGATIVE
	c3 := cast(i8)NEGATIVE
	printf("c1=%u c2=%f c3=%d\n", c1, c2, c3)
	// constant float that is integral converts implicitly to integer types
	n: u8 = WHOLE_F
	m: i64 = WHOLE_F * WHOLE_F * WHOLE_F
	printf("n=%u m=%lld\n", n, m)
	// conversion from constant to bool comparisons
	printf("cmp: %d %d\n", A == 100, H == 255)
	// typed constant feeding other conversions at runtime
	K : u16 : 0xFFFF
	k := K
	printf("k=%u i16(k)=%d i32(k)=%d\n", k, i16(k), i32(k))
}
