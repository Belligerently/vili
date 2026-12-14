// Tests widening conversions: sign extension from signed sources and zero extension from unsigned sources.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

from_i8 :: proc(x: i8) {
	printf("i8 %d -> i16 %d i32 %d i64 %lld int %lld u16 %u u32 %u u64 %llu uint %llu\n",
		x, i16(x), i32(x), i64(x), int(x), u16(x), u32(x), u64(x), uint(x))
}

from_u8 :: proc(x: u8) {
	printf("u8 %u -> i16 %d i32 %d i64 %lld u16 %u u32 %u u64 %llu\n",
		x, i16(x), i32(x), i64(x), u16(x), u32(x), u64(x))
}

from_i16 :: proc(x: i16) {
	printf("i16 %d -> i32 %d i64 %lld u32 %u u64 %llu\n", x, i32(x), i64(x), u32(x), u64(x))
}

from_u16 :: proc(x: u16) {
	printf("u16 %u -> i32 %d i64 %lld u32 %u u64 %llu\n", x, i32(x), i64(x), u32(x), u64(x))
}

from_i32 :: proc(x: i32) {
	printf("i32 %d -> i64 %lld int %lld u64 %llu uint %llu\n", x, i64(x), int(x), u64(x), uint(x))
}

from_u32 :: proc(x: u32) {
	printf("u32 %u -> i64 %lld int %lld u64 %llu\n", x, i64(x), int(x), u64(x))
}

main :: proc() {
	from_i8(-1); from_i8(-128); from_i8(127); from_i8(0); from_i8(-2)
	from_u8(255); from_u8(128); from_u8(127); from_u8(0)
	from_i16(-1); from_i16(-32768); from_i16(32767); from_i16(-300)
	from_u16(65535); from_u16(32768); from_u16(1)
	from_i32(-1); from_i32(-2147483648); from_i32(2147483647); from_i32(-70000)
	from_u32(0xFFFFFFFF); from_u32(0x80000000); from_u32(42)

	// chains of conversions
	a: i8 = -5
	b := u8(a)
	c := i32(b)
	d := i32(a)
	printf("chain: u8(-5)=%u i32(u8)=%d i32(i8)=%d\n", b, c, d)
	e: u16 = 0xFF80
	printf("i8(u16 0xFF80)=%d i16(u16)=%d i32(i16(u16))=%d i32(u16)=%d\n", i8(e), i16(e), i32(i16(e)), i32(e))
	r: rune = -1
	printf("rune -1 -> u32 %u i64 %lld\n", u32(r), i64(r))
}
