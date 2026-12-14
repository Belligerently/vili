// Tests the C ABI for every scalar type as argument and result, including sign/zero extension of small ints.
package main

foreign import libc "system:System"
foreign import abi "abi_scalars.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

foreign abi {
	c_take_i8 :: proc "c" (x: i8) -> i8 ---
	c_take_u8 :: proc "c" (x: u8) -> u8 ---
	c_take_i16 :: proc "c" (x: i16) -> i16 ---
	c_take_u16 :: proc "c" (x: u16) -> u16 ---
	c_take_i32 :: proc "c" (x: i32) -> i32 ---
	c_take_u32 :: proc "c" (x: u32) -> u32 ---
	c_take_i64 :: proc "c" (x: i64) -> i64 ---
	c_take_u64 :: proc "c" (x: u64) -> u64 ---
	c_take_f32 :: proc "c" (x: f32) -> f32 ---
	c_take_f64 :: proc "c" (x: f64) -> f64 ---
	c_take_bool :: proc "c" (x: bool) -> bool ---
	c_ret_i8_neg :: proc "c" () -> i8 ---
	c_ret_u8_max :: proc "c" () -> u8 ---
	c_ret_i16_min :: proc "c" () -> i16 ---
	c_ret_u16_max :: proc "c" () -> u16 ---
	c_ret_i32_min :: proc "c" () -> i32 ---
	c_ret_u32_max :: proc "c" () -> u32 ---
	c_ret_i64_min :: proc "c" () -> i64 ---
	c_ret_u64_max :: proc "c" () -> u64 ---
	c_ret_f32 :: proc "c" () -> f32 ---
	c_ret_f64 :: proc "c" () -> f64 ---
	c_ret_true :: proc "c" () -> bool ---
	c_ret_false :: proc "c" () -> bool ---
	c_check_ext :: proc "c" (a: i8, b: u8, c: i16, d: u16) -> i32 ---
}

main :: proc() {
	printf("O i8 -> %d\n", c_take_i8(-1))
	printf("O i8 -> %d\n", c_take_i8(-128))
	printf("O u8 -> %u\n", c_take_u8(255))
	printf("O u8 -> %u\n", c_take_u8(127))
	printf("O i16 -> %d\n", c_take_i16(-32768))
	printf("O i16 -> %d\n", c_take_i16(-3))
	printf("O u16 -> %u\n", c_take_u16(65535))
	printf("O i32 -> %d\n", c_take_i32(-2147483648))
	printf("O u32 -> %u\n", c_take_u32(0x8000_0001))
	printf("O i64 -> %lld\n", c_take_i64(-9223372036854775807))
	printf("O u64 -> %llu\n", c_take_u64(0xFFFF_FFFF_FFFF_FFFF))
	printf("O f32 -> %f\n", c_take_f32(-3.75))
	printf("O f64 -> %.10f\n", c_take_f64(1.0 / 3.0))
	printf("O bool -> %d %d\n", c_take_bool(true), c_take_bool(false))

	// runtime-computed small values (upper register bits must not leak)
	big: i32 = 0x1234_56FF
	printf("O i8 trunc -> %d\n", c_take_i8(i8(big)))
	printf("O u8 trunc -> %u\n", c_take_u8(u8(big)))
	printf("O i16 trunc -> %d\n", c_take_i16(i16(big)))

	printf("O rets: %d %u %d %u\n", c_ret_i8_neg(), c_ret_u8_max(), c_ret_i16_min(), c_ret_u16_max())
	printf("O rets: %d %u %lld %llu\n", c_ret_i32_min(), c_ret_u32_max(), c_ret_i64_min(), c_ret_u64_max())
	printf("O rets: %.9f %e %d %d\n", c_ret_f32(), c_ret_f64(), c_ret_true(), c_ret_false())
	// returned small ints widened in Odin
	w1 := i64(c_ret_i8_neg())
	w2 := i64(c_ret_u8_max())
	w3 := i32(c_ret_i16_min())
	w4 := u64(c_ret_u16_max())
	printf("O widened: %lld %lld %d %llu\n", w1, w2, w3, w4)
	printf("O compare: %d %d %d\n", c_ret_i8_neg() < 0, c_ret_u8_max() > 200, c_ret_true() && !c_ret_false())
	m1: i8 = -1
	printf("O check_ext -> %d\n", c_check_ext(m1, u8(m1), i16(m1), u16(i16(m1))))
}
