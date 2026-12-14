// C side of abi_callbacks: C calls back into Odin @(export) proc "c" procedures with many and mixed arguments.
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>

extern int64_t odin_sum10(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e,
                          int64_t f, int64_t g, int64_t h, int64_t i, int64_t j);
extern double odin_fsum10(double a, float b, double c, float d, double e,
                          float f, double g, float h, double i, float j);
extern int32_t odin_small(int8_t a, uint8_t b, int16_t c, uint16_t d, bool e);
extern double odin_mixed(int32_t a, double b, int8_t c, float d, uint64_t e, double f, uint16_t g, float h,
                         int64_t i, double j, bool k, float l, int16_t m, double n, uint8_t o, float p,
                         int32_t q, double r);
extern int8_t odin_ret_i8(int32_t x);
extern uint8_t odin_ret_u8(int32_t x);
extern int16_t odin_ret_i16(int32_t x);
extern uint16_t odin_ret_u16(int32_t x);
extern bool odin_ret_bool(int32_t x);
extern float odin_ret_f32(double x);
extern void odin_note(int32_t tag);

int64_t c_drive(int32_t round) {
	printf("C drive round %d\n", round);
	int64_t s = odin_sum10(1, 2, 3, 4, 5, 6, 7, 8, 9, 10 * (int64_t)round);
	printf("C got sum10=%lld\n", (long long)s);
	double fs = odin_fsum10(0.5, 1.5f, 2.5, 3.5f, 4.5, 5.5f, 6.5, 7.5f, 8.5, 9.5f * (float)round);
	printf("C got fsum10=%g\n", fs);
	int32_t sm = odin_small(-1, 255, -32768, 65535, true);
	printf("C got small=%d\n", sm);
	double mx = odin_mixed(-7, 0.25, -128, 1.5f, UINT64_MAX, -2.75, 65535, 3.25f,
	                       INT64_MIN, 1e10, true, -0.5f, -2, 0.125, 200, 9.0f,
	                       round, 100.5);
	printf("C got mixed=%.4f\n", mx);
	// results of small-int callbacks must be properly extended for C
	int8_t r1 = odin_ret_i8(200);
	uint8_t r2 = odin_ret_u8(-1);
	int16_t r3 = odin_ret_i16(40000);
	uint16_t r4 = odin_ret_u16(-2);
	bool r5 = odin_ret_bool(3);
	bool r6 = odin_ret_bool(4);
	float r7 = odin_ret_f32(0.1);
	printf("C got rets: %d %d %d %d %d %d %.9g\n", (int)r1, (int)r2, (int)r3, (int)r4, (int)r5, (int)r6, (double)r7);
	int wide = r1 + r2 + r3 + r4;
	printf("C widened sum=%d\n", wide);
	odin_note(round * 100);
	return s + (int64_t)fs + sm;
}

// callbacks can recurse: C -> Odin -> C -> Odin
extern int32_t odin_countdown(int32_t n);
int32_t c_countdown(int32_t n) {
	printf("C countdown %d\n", n);
	if (n <= 0) return 0;
	return 1 + odin_countdown(n - 1);
}
