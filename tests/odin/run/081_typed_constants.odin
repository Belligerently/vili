// Tests typed constants (N : T : v), their use in arithmetic and conversions, and constants of every scalar type.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

C_I8 : i8 : -100
C_U8 : u8 : 200
C_I16 : i16 : -30000
C_U16 : u16 : 60000
C_I32 : i32 : -2000000000
C_U32 : u32 : 4000000000
C_I64 : i64 : -9000000000000000000
C_U64 : u64 : 18000000000000000000
C_INT : int : 123456789
C_UINT : uint : 987654321
C_F32 : f32 : 1.25
C_F64 : f64 : -2.5e-3
C_BOOL : bool : true
C_RUNE : rune : 'Z'
C_BYTE : byte : 'q'
DERIVED : i32 : C_I32 / 1000 + 7
DERIVED_F : f64 : C_F64 * 4

main :: proc() {
	printf("%d %u %d %u %d %u\n", C_I8, C_U8, C_I16, C_U16, C_I32, C_U32)
	printf("%lld %llu %lld %llu\n", C_I64, C_U64, C_INT, C_UINT)
	printf("%f %f %d %c %c\n", C_F32, C_F64, C_BOOL, C_RUNE, C_BYTE)
	printf("DERIVED=%d DERIVED_F=%f\n", DERIVED, DERIVED_F)
	// runtime arithmetic with typed constants wraps at the constant's type
	x: i8 = 50
	printf("x+C_I8=%d x-C_I8=%d\n", x + C_I8, x - C_I8)
	y: u8 = 100
	printf("y+C_U8=%u\n", y + C_U8)
	z: u32 = 1000000000
	printf("z+C_U32=%u\n", z + C_U32)
	// conversions of typed constants
	printf("i32(C_I8)=%d u8(C_I8 var)=%u f64(C_I32)=%f i64(C_F32*4)=%lld\n", i32(C_I8), u8(x + C_I8), f64(C_I32), i64(C_F32 * 4))
	// local typed constants
	LIMIT : u16 : 1000
	count: u16 = 0
	for i: u16 = 0; i < LIMIT; i += 7 {
		count += 1
	}
	printf("count=%u\n", count)
	STEP : f32 : 0.5
	acc: f32 = 0
	for i := 0; i < 9; i += 1 {
		acc += STEP
	}
	printf("acc=%f\n", acc)
	// comparisons with constants
	printf("cmp: %d %d %d\n", C_I64 < 0, C_U64 > 1 << 63, C_RUNE == 'Z')
}
