// C side of abi_extension. Apple arm64 requires the CALLER to sign/zero-extend integer arguments
// narrower than 32 bits, so these C functions deliberately declare 32-bit parameters while the Odin
// side declares the narrow types: C then observes exactly what the caller put in the register/stack slot.
// Also passes special float values (NaN, inf, -0.0, subnormals) across the boundary.
#include <stdint.h>
#include <stdio.h>
#include <math.h>

int32_t c_seen_i8(int32_t x) { printf("C seen i8 as int: %d\n", x); return x; }
int32_t c_seen_u8(int32_t x) { printf("C seen u8 as int: %d\n", x); return x; }
int32_t c_seen_i16(int32_t x) { printf("C seen i16 as int: %d\n", x); return x; }
int32_t c_seen_u16(int32_t x) { printf("C seen u16 as int: %d\n", x); return x; }
int32_t c_seen_bool(int32_t x) { printf("C seen bool as int: %d\n", x); return x; }

// nine narrow args: the ninth is passed on the stack (Apple packs it at natural size, so declare it narrow here)
int32_t c_seen_many(int32_t a, int32_t b, int32_t c, int32_t d, int32_t e, int32_t f, int32_t g, int32_t h, int8_t i) {
	printf("C seen many: %d %d %d %d %d %d %d %d %d\n", a, b, c, d, e, f, g, h, (int)i);
	return a + b + c + d + e + f + g + h + i;
}

static void describe(const char *tag, double x) {
	// the sign of a NaN is not meaningful, so it is reported as -1
	printf("C %s: isnan=%d isinf=%d signbit=%d fpclass=%s value=%g\n", tag, isnan(x) ? 1 : 0, isinf(x) ? 1 : 0,
		isnan(x) ? -1 : (signbit(x) ? 1 : 0),
		fpclassify(x) == FP_NAN ? "nan" : fpclassify(x) == FP_INFINITE ? "inf" : fpclassify(x) == FP_ZERO ? "zero" :
		fpclassify(x) == FP_SUBNORMAL ? "subnormal" : "normal", isnan(x) ? 0.0 : x);
}

double c_describe_f64(double x) { describe("f64", x); return -x; }
float c_describe_f32(float x) { describe("f32", (double)x); return x * 2.0f; }
double c_make_inf(int32_t sign) { return sign < 0 ? -INFINITY : INFINITY; }
double c_make_nan(void) { return NAN; }
double c_make_negzero(void) { return -0.0; }
float c_make_f32_subnormal(void) { return 1.0e-40f; }
