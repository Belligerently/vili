// C side of abi_scalars: receives and returns every scalar type; prints what it received.
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>

int8_t c_take_i8(int8_t x) { printf("C i8 %d\n", (int)x); return (int8_t)(x - 1); }
uint8_t c_take_u8(uint8_t x) { printf("C u8 %d\n", (int)x); return (uint8_t)(x + 1); }
int16_t c_take_i16(int16_t x) { printf("C i16 %d\n", (int)x); return (int16_t)(x * 2); }
uint16_t c_take_u16(uint16_t x) { printf("C u16 %d\n", (int)x); return (uint16_t)(x + 7); }
int32_t c_take_i32(int32_t x) { printf("C i32 %d\n", x); return (int32_t)(0u - (uint32_t)x); }
uint32_t c_take_u32(uint32_t x) { printf("C u32 %u\n", x); return x ^ 0xFFFFFFFFu; }
int64_t c_take_i64(int64_t x) { printf("C i64 %lld\n", (long long)x); return x / 3; }
uint64_t c_take_u64(uint64_t x) { printf("C u64 %llu\n", (unsigned long long)x); return x >> 1; }
float c_take_f32(float x) { printf("C f32 %.6f\n", (double)x); return x * 0.5f; }
double c_take_f64(double x) { printf("C f64 %.10f\n", x); return x * x; }
bool c_take_bool(bool x) { printf("C bool %d\n", (int)x); return !x; }

// returns that need sign/zero extension by the receiver
int8_t c_ret_i8_neg(void) { return -1; }
uint8_t c_ret_u8_max(void) { return 255; }
int16_t c_ret_i16_min(void) { return -32768; }
uint16_t c_ret_u16_max(void) { return 65535; }
int32_t c_ret_i32_min(void) { return INT32_MIN; }
uint32_t c_ret_u32_max(void) { return UINT32_MAX; }
int64_t c_ret_i64_min(void) { return INT64_MIN; }
uint64_t c_ret_u64_max(void) { return UINT64_MAX; }
float c_ret_f32(void) { return 1.0f / 3.0f; }
double c_ret_f64(void) { return -2.5e-300; }
bool c_ret_true(void) { return true; }
bool c_ret_false(void) { return false; }

// a small-int argument checked on the C side after widening to int
int c_check_ext(int8_t a, uint8_t b, int16_t c, uint16_t d) {
	int ok = (a == -1) && (b == 255) && (c == -1) && (d == 65535);
	printf("C ext a=%d b=%d c=%d d=%d ok=%d\n", (int)a, (int)b, (int)c, (int)d, ok);
	return (int)a + (int)b + (int)c + (int)d;
}
