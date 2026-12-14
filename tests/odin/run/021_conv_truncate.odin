// Tests narrowing conversions (truncation) and same-width signedness reinterpretation for all integer widths.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

narrow_i64 :: proc(x: i64) {
	printf("i64 %lld -> i32 %d u32 %u i16 %d u16 %u i8 %d u8 %u\n", x, i32(x), u32(x), i16(x), u16(x), i8(x), u8(x))
}

narrow_u64 :: proc(x: u64) {
	printf("u64 %llu -> i64 %lld i32 %d u32 %u i16 %d u16 %u i8 %d u8 %u\n", x, i64(x), i32(x), u32(x), i16(x), u16(x), i8(x), u8(x))
}

narrow_i32 :: proc(x: i32) {
	printf("i32 %d -> u32 %u i16 %d u16 %u i8 %d u8 %u\n", x, u32(x), i16(x), u16(x), i8(x), u8(x))
}

narrow_u16 :: proc(x: u16) {
	printf("u16 %u -> i16 %d i8 %d u8 %u\n", x, i16(x), i8(x), u8(x))
}

main :: proc() {
	narrow_i64(0x1_2345_6789)
	narrow_i64(-1)
	narrow_i64(-129)
	narrow_i64(0x7FFF_FFFF_FFFF_FFFF)
	narrow_i64(-0x8000_0000_0000_0000)
	narrow_i64(0x0000_0000_8000_8080)
	narrow_u64(0xFFFF_FFFF_FFFF_FFFF)
	narrow_u64(0x8000_0000_0000_0000)
	narrow_u64(0xDEAD_BEEF_CAFE_BABE)
	narrow_u64(256)
	narrow_i32(-1)
	narrow_i32(65535)
	narrow_i32(32768)
	narrow_i32(-32769)
	narrow_i32(200)
	narrow_u16(0xFFFF)
	narrow_u16(0x8080)
	narrow_u16(0x017F)

	// same-width reinterpretation
	a: i8 = -100
	b: u8 = 156
	printf("i8->u8 %u u8->i8 %d\n", u8(a), i8(b))
	c: i16 = -1
	d: u16 = 40000
	printf("i16->u16 %u u16->i16 %d\n", u16(c), i16(d))
	e: i32 = -2147483648
	f: u32 = 3000000000
	printf("i32->u32 %u u32->i32 %d\n", u32(e), i32(f))
	g: i64 = -2
	h: u64 = 0x8000_0000_0000_0001
	printf("i64->u64 %llu u64->i64 %lld int->uint %llu uint->int %lld\n", u64(g), i64(h), uint(int(g)), int(uint(h)))
	// round-trip through narrow types
	x: int = 1000
	printf("roundtrip: %lld %lld %lld\n", int(i8(x)), int(u8(x)), int(i16(x * 100)))
	// truncation in an expression context
	s: i32 = 0
	for i: i64 = 0; i < 10; i += 1 {
		s += i32(u8(i * 37 + 200))
	}
	printf("s=%d\n", s)
}
