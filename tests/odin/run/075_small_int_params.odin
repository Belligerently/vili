// Tests small-int (i8/u8/i16/u16/bool) parameters and results: sign/zero extension across calls and wrapping returns.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

inc_i8 :: proc(x: i8) -> i8 { return x + 1 }
inc_u8 :: proc(x: u8) -> u8 { return x + 1 }
dbl_i16 :: proc(x: i16) -> i16 { return x * 2 }
dbl_u16 :: proc(x: u16) -> u16 { return x * 2 }
not_b :: proc(b: bool) -> bool { return !b }
is_neg :: proc(x: i8) -> bool { return x < 0 }
widen_i8 :: proc(x: i8) -> i64 { return i64(x) }
widen_u8 :: proc(x: u8) -> i64 { return i64(x) }
widen_i16 :: proc(x: i16) -> i32 { return i32(x) }
widen_u16 :: proc(x: u16) -> u64 { return u64(x) }
narrow_to_i8 :: proc(x: i32) -> i8 { return i8(x) }
narrow_to_u8 :: proc(x: i64) -> u8 { return u8(x) }
c_add_i8 :: proc "c" (a, b: i8) -> i8 { return a + b }
c_add_u16 :: proc "c" (a, b: u16) -> u16 { return a + b }
c_bool_and :: proc "c" (a, b: bool) -> bool { return a && b }

main :: proc() {
	printf("inc_i8: %d %d %d\n", inc_i8(127), inc_i8(-1), inc_i8(-128))
	printf("inc_u8: %u %u\n", inc_u8(255), inc_u8(0))
	printf("dbl_i16: %d %d %d\n", dbl_i16(16384), dbl_i16(-16385), dbl_i16(-1))
	printf("dbl_u16: %u %u\n", dbl_u16(32768), dbl_u16(40000))
	printf("not_b: %d %d is_neg: %d %d %d\n", not_b(true), not_b(false), is_neg(-128), is_neg(127), is_neg(0))
	// results of small-int procs used directly in wider arithmetic
	s: i64 = widen_i8(inc_i8(127)) + widen_u8(inc_u8(255)) + i64(widen_i16(dbl_i16(-16385)))
	printf("s=%lld widen_u16=%llu\n", s, widen_u16(dbl_u16(65535)))
	printf("narrow: %d %d %u %u\n", narrow_to_i8(200), narrow_to_i8(-129), narrow_to_u8(-1), narrow_to_u8(0x1234))
	printf("c: %d %u %d %d\n", c_add_i8(100, 100), c_add_u16(65535, 2), c_bool_and(true, true), c_bool_and(true, false))
	// compare small-int results without explicit conversions
	if inc_i8(127) < 0 { printf("wrapped negative\n") }
	if inc_u8(255) == 0 { printf("wrapped zero\n") }
	// loop accumulating via small-int procs
	v: i8 = 120
	for i := 0; i < 16; i += 1 {
		v = inc_i8(v)
		printf("%d ", v)
	}
	printf("\n")
	w: u16 = 3
	for i := 0; i < 18; i += 1 {
		w = dbl_u16(w)
	}
	printf("w=%u\n", w)
	cnt := 0
	b := false
	for i := 0; i < 7; i += 1 {
		b = not_b(b)
		if b { cnt += 1 }
	}
	printf("cnt=%lld b=%d\n", cnt, b)
}
