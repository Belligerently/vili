// M7.5 SIMD benchmark: the same kernels as simd_kernels.odin with Clang vector extensions.
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>

#define N 4096
#define REPS 20000
#ifndef KERNEL
#define KERNEL 0
#endif
#define ON(k) (KERNEL == 0 || KERNEL == (k))

typedef float f4 __attribute__((ext_vector_type(4)));
typedef uint16_t u16x8 __attribute__((ext_vector_type(8)));
typedef int32_t i4 __attribute__((ext_vector_type(4)));
typedef uint32_t u4 __attribute__((ext_vector_type(4)));

static void saxpy(f4 *y, const f4 *x, int n, float a) {
	f4 av = a;
	for (int i = 0; i < n; i++) y[i] = y[i] + av * x[i];
}

static float dot(const f4 *x, const f4 *y, int n) {
	f4 acc = 0;
	for (int i = 0; i < n; i++) acc = acc + x[i] * y[i];
	return ((acc[0] + acc[1]) + acc[2]) + acc[3];
}

static void clamp_sel(i4 *v, int n, i4 lo, i4 hi) {
	for (int i = 0; i < n; i++) {
		i4 x = __builtin_elementwise_max(__builtin_elementwise_min(v[i], hi), lo);
		i4 m = x > 0;
		v[i] = m ? x : -x;
	}
}

static void sat(u16x8 *v, int n, u16x8 w) {
	for (int i = 0; i < n; i++) v[i] = __builtin_elementwise_add_sat(v[i], w);
}

static int32_t shifts(const i4 *v, int n) {
	i4 acc = 0;
	u4 sh = {1, 2, 3, 4};
	for (int i = 0; i < n; i++) acc ^= v[i] >> (i4)sh;
	return acc[0] ^ acc[1] ^ acc[2] ^ acc[3];
}

int main(void) {
	f4 *xs = malloc(sizeof(f4) * N / 4), *ys = malloc(sizeof(f4) * N / 4);
	i4 *is = malloc(sizeof(i4) * N / 4);
	u16x8 *us = malloc(sizeof(u16x8) * N / 8);
	for (int i = 0; i < N / 4; i++) {
		float f = (float)(i % 97);
		xs[i] = (f4){f, f + 1, f + 2, f + 3};
		ys[i] = (f4){1, 2, 3, 4};
		is[i] = (i4){i - 500, i * 3 - 2000, i % 13, -i};
	}
	for (int i = 0; i < N / 8; i++) us[i] = (u16x8)(uint16_t)(i * 31);
	double sum = 0;
	int64_t ck = 0;
	for (int r = 0; r < REPS; r++) {
		if (ON(1)) saxpy(ys, xs, N / 4, 0.0001f);
		if (ON(2)) sum += dot(xs, ys, N / 4);
		if (ON(3)) clamp_sel(is, N / 4, (i4)-1000, (i4)1000);
		if (ON(4)) sat(us, N / 8, (u16x8)(uint16_t)(r & 7));
		if (ON(5)) ck += shifts(is, N / 4);
	}
	uint64_t usum = 0;
	for (int i = 0; i < N / 8; i++) {
		uint16_t s = 0;
		for (int k = 0; k < 8; k++) s += us[i][k];
		usum += s;
	}
	double ysum = 0;
	for (int i = 0; i < N / 4; i++) ysum += ((ys[i][0] + ys[i][1]) + ys[i][2]) + ys[i][3];
	int64_t isum = 0;
	for (int i = 0; i < N / 4; i++) isum += (int32_t)((uint32_t)is[i][0] + (uint32_t)is[i][1] + (uint32_t)is[i][2] + (uint32_t)is[i][3]);
	printf("%.6e %lld %llu %.6e %lld\n", sum, (long long)ck, (unsigned long long)usum, ysum, (long long)isum);
	return 0;
}
