// C side of abi_simd (M7.5): #simd vectors across the Darwin arm64 C ABI, compiled by
// Apple clang. AAPCS64: a short vector (8 or 16 bytes) goes in the next SIMD register (d or
// q), a homogeneous short-vector aggregate of up to four in consecutive ones or entirely on
// the stack, a larger vector or aggregate by address; a 4-byte vector is coerced to an
// integer register. Results come back in v0..v3 or through x8.
#include <stdint.h>
#include <stdio.h>

typedef float f4 __attribute__((vector_size(16)));
typedef double d2 __attribute__((vector_size(16)));
typedef int32_t i4 __attribute__((vector_size(16)));
typedef uint8_t b16 __attribute__((vector_size(16)));
typedef float f2 __attribute__((vector_size(8)));
typedef uint8_t b8 __attribute__((vector_size(8)));
typedef uint8_t b4 __attribute__((vector_size(4)));
typedef float f8 __attribute__((vector_size(32)));
typedef struct { f4 a, b; } F4x2;
typedef struct { f4 v[4]; } F4x4;
typedef struct { f4 v[5]; } F4x5;
typedef struct { f2 a, b, c; } F2x3;
typedef struct { f4 a; f2 b; } Mixed;

static void show4(const char *tag, f4 v) { printf("C: %s %g %g %g %g\n", tag, v[0], v[1], v[2], v[3]); }
static void show2(const char *tag, f2 v) { printf("C: %s %g %g\n", tag, v[0], v[1]); }

f4 c_add_f4(f4 a, f4 b) { show4("add a", a); show4("add b", b); return a + b; }
i4 c_mix(int64_t k, i4 a, double d, i4 b) {
	printf("C: mix %lld %d %d %d %d | %g | %d %d %d %d\n", (long long)k, a[0], a[1], a[2], a[3], d, b[0], b[1], b[2], b[3]);
	return a * b + (int32_t)k;
}
d2 c_d2(d2 a) { printf("C: d2 %g %g\n", a[0], a[1]); return a * 2; }
b16 c_b16(b16 a, b16 b) { printf("C: b16 %u %u %u\n", a[0], a[15], b[7]); return a ^ b; }
f2 c_f2(f2 a, float s, f2 b) { show2("f2 a", a); show2("f2 b", b); printf("C: f2 s %g\n", s); return a * b + s; }
b8 c_b8(b8 a) { printf("C: b8 %u %u\n", a[0], a[7]); return a + a; }
F4x2 c_pair(F4x2 p) { show4("pair a", p.a); show4("pair b", p.b); F4x2 r = { p.b, p.a + p.b }; return r; }
F4x4 c_quad(F4x4 q) {
	for (int i = 0; i < 4; i++) show4("quad", q.v[i]);
	F4x4 r; for (int i = 0; i < 4; i++) r.v[i] = q.v[3 - i] * (float)(i + 1); return r;
}
F4x5 c_five(F4x5 q) { show4("five 4", q.v[4]); q.v[0] = q.v[4]; return q; }
F2x3 c_f2x3(F2x3 t) { show2("f2x3 c", t.c); F2x3 r = { t.c, t.b, t.a }; return r; }
// Seven doubles leave one SIMD register: the two-vector aggregate goes on the stack, and so
// does the vector after it (v7 is not used once the aggregate was put on the stack).
f4 c_spill(double a0, double a1, double a2, double a3, double a4, double a5, double a6, F4x2 p, f4 after) {
	printf("C: spill %g %g\n", a0, a6);
	show4("spill p.b", p.b);
	show4("spill after", after);
	return p.a + after;
}
// Nine vectors: v0..v7, then the stack (16-byte aligned).
f4 c_nine(f4 a0, f4 a1, f4 a2, f4 a3, f4 a4, f4 a5, f4 a6, f4 a7, int64_t k, f4 a8) {
	show4("nine 7", a7);
	show4("nine 8", a8);
	return a0 + a1 + a2 + a3 + a4 + a5 + a6 + a7 + a8 + (float)k;
}
f8 c_f8(f8 a) { printf("C: f8 %g %g\n", a[0], a[7]); return a + a; }
uint32_t c_b4(b4 a, int k) { printf("C: b4 %u %u %d\n", a[0], a[3], k); return a[0] + a[1] + a[2] + a[3] + (uint32_t)k; }
Mixed c_mixed(Mixed m) { show4("mixed a", m.a); show2("mixed b", m.b); Mixed r = { m.a * 2, m.b * 3 }; return r; }

// Calls back into Odin through function pointers.
void c_drive(f4 (*cb)(f4, f2, F4x2), F4x2 (*cb2)(int64_t, F4x2), d2 (*cb3)(d2)) {
	f4 x = {1, 2, 3, 4};
	f2 y = {10, 20};
	F4x2 p = {{5, 6, 7, 8}, {-1, -2, -3, -4}};
	show4("cb", cb(x, y, p));
	F4x2 r = cb2(7, p);
	show4("cb2 a", r.a);
	show4("cb2 b", r.b);
	d2 z = {0.5, -0.25};
	d2 w = cb3(z);
	printf("C: cb3 %g %g\n", w[0], w[1]);
}
