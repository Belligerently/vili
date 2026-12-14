// C side of abi_many_args: functions with more than 8 integer and/or float arguments (stack-passed),
// including small types that Apple arm64 packs on the stack at their natural size.
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>

int64_t c_ints12(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f,
                 int64_t g, int64_t h, int64_t i, int64_t j, int64_t k, int64_t l) {
	printf("C ints12: %lld %lld %lld %lld %lld %lld %lld %lld %lld %lld %lld %lld\n",
		(long long)a, (long long)b, (long long)c, (long long)d, (long long)e, (long long)f,
		(long long)g, (long long)h, (long long)i, (long long)j, (long long)k, (long long)l);
	// unsigned arithmetic so wrapping is well defined in C
	uint64_t t = (uint64_t)a + 2u*(uint64_t)b + 3u*(uint64_t)c + 4u*(uint64_t)d + 5u*(uint64_t)e + 6u*(uint64_t)f
		+ 7u*(uint64_t)g + 8u*(uint64_t)h + 9u*(uint64_t)i + 10u*(uint64_t)j + 11u*(uint64_t)k + 12u*(uint64_t)l;
	return (int64_t)t;
}

double c_doubles10(double a, double b, double c, double d, double e,
                   double f, double g, double h, double i, double j) {
	printf("C doubles10: %g %g %g %g %g %g %g %g %g %g\n", a, b, c, d, e, f, g, h, i, j);
	return a - b + c - d + e - f + g - h + i - j;
}

float c_floats11(float a, float b, float c, float d, float e, float f,
                 float g, float h, float i, float j, float k) {
	printf("C floats11: %g %g %g %g %g %g %g %g %g %g %g\n", a, b, c, d, e, f, g, h, i, j, k);
	return a + b + c + d + e + f + g + h + i + j + k;
}

// 10 small ints: the last two go on the stack, packed by natural size on Apple arm64
int32_t c_small10(int8_t a, uint8_t b, int16_t c, uint16_t d, int8_t e,
                  uint8_t f, int16_t g, uint16_t h, int8_t i, int16_t j) {
	printf("C small10: %d %d %d %d %d %d %d %d %d %d\n", a, b, c, d, e, f, g, h, i, j);
	return a + b + c + d + e + f + g + h + i + j;
}

// stack-passed small types mixed with larger ones
int64_t c_stack_mix(int64_t r0, int64_t r1, int64_t r2, int64_t r3, int64_t r4, int64_t r5, int64_t r6, int64_t r7,
                    int8_t s0, int16_t s1, int32_t s2, int8_t s3, int64_t s4, uint8_t s5, bool s6, uint16_t s7) {
	printf("C stack_mix regs: %lld %lld %lld %lld %lld %lld %lld %lld\n",
		(long long)r0, (long long)r1, (long long)r2, (long long)r3, (long long)r4, (long long)r5, (long long)r6, (long long)r7);
	printf("C stack_mix stack: %d %d %d %d %lld %d %d %d\n", s0, s1, s2, s3, (long long)s4, s5, (int)s6, s7);
	return r0 + r7 + s0 + s1 + s2 + s3 + s4 + s5 + s6 + s7;
}

// interleaved ints and floats: 9 of each so both register files overflow
double c_interleaved(int32_t i0, double d0, int64_t i1, float f1, uint8_t i2, double d2, int16_t i3, float f3,
                     uint32_t i4, double d4, int8_t i5, float f5, uint64_t i6, double d6, bool i7, float f7,
                     int32_t i8v, double d8, uint16_t i9, float f9) {
	printf("C interleaved ints: %d %lld %d %d %u %d %llu %d %d %d\n",
		i0, (long long)i1, i2, i3, i4, i5, (unsigned long long)i6, (int)i7, i8v, i9);
	printf("C interleaved floats: %g %g %g %g %g %g %g %g %g %g\n",
		d0, (double)f1, d2, (double)f3, d4, (double)f5, d6, (double)f7, d8, (double)f9);
	return i0 + d0 + (double)i1 + f1 + i2 + d2 + i3 + f3 + i4 + d4 + i5 + f5 + (double)i6 + d6 + i7 + f7 + i8v + d8 + i9 + f9;
}

// a C variadic function called from Odin through #c_vararg
#include <stdarg.h>
int64_t c_sum_varargs(int32_t count, ...) {
	va_list ap;
	va_start(ap, count);
	int64_t total = 0;
	for (int32_t k = 0; k < count; k++) {
		int64_t v = va_arg(ap, int64_t);
		printf("C vararg[%d]=%lld\n", k, (long long)v);
		total += v;
	}
	va_end(ap);
	return total;
}

double c_mixed_varargs(int32_t count, ...) {
	// pattern: int (promoted), double, repeated `count` times
	va_list ap;
	va_start(ap, count);
	double total = 0;
	for (int32_t k = 0; k < count; k++) {
		int iv = va_arg(ap, int);
		double dv = va_arg(ap, double);
		printf("C mixed vararg[%d]=%d,%g\n", k, iv, dv);
		total += iv * dv;
	}
	va_end(ap);
	return total;
}
