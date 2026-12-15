// C side of abi_aggregates (M3B): structs of every AAPCS64 class passed and returned by
// value in both directions, including register exhaustion and 16-byte-aligned pairs.
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>

typedef struct { uint8_t a; } S1;
typedef struct { uint8_t a, b, c; } S3;
typedef struct { int32_t a, b; } S8;
typedef struct { int32_t a, b, c; } S12;
typedef struct { int64_t a, b; } S16;
typedef struct { int64_t a; double b; int64_t c; } S24;
typedef struct { int64_t v[5]; } S40;
typedef struct { float x, y; } H2;
typedef struct { float x, y, z; } H3;
typedef struct { double a, b, c, d; } H4;
typedef struct { uint8_t a; float b; } Mixed;
typedef struct { int16_t s; uint8_t arr[5]; } Odd;
typedef struct __attribute__((aligned(16))) { int64_t a, b; } A16;

S1 c_s1(S1 x) { return (S1){(uint8_t)(x.a + 1)}; }
S3 c_s3(S3 x) { return (S3){x.c, x.b, x.a}; }
S8 c_s8(S8 x) { return (S8){x.b, x.a}; }
S12 c_s12(S12 x) { return (S12){x.a + x.b, x.b + x.c, x.c + x.a}; }
S16 c_s16(S16 x) { return (S16){x.b, x.a}; }
S24 c_s24(S24 x) { return (S24){x.c, x.b * 2, x.a}; }
S40 c_s40(S40 x) { S40 r; for (int i = 0; i < 5; i++) r.v[i] = x.v[4 - i]; return r; }
H2 c_h2(H2 x) { return (H2){x.y, x.x}; }
H3 c_h3(H3 x) { return (H3){x.z, x.y, x.x}; }
H4 c_h4(H4 x) { return (H4){x.d, x.c, x.b, x.a}; }
Mixed c_mixed(Mixed x) { return (Mixed){(uint8_t)(x.a * 2), x.b * 2}; }
Odd c_odd(Odd x) { Odd r = x; r.s = -x.s; r.arr[4] = (uint8_t)(x.arr[0] + x.arr[4]); return r; }
A16 c_a16(int32_t pad, A16 x) { return (A16){x.a + pad, x.b - pad}; }
// On the stack after eight integers and an i32: the aggregate is 16-byte aligned.
int64_t c_a16_stack(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, int64_t h, int32_t p, A16 x, int32_t q) {
	return a + b + c + d + e + f + g + h + p * 10 + x.a * 100 + x.b * 1000 + q * 10000;
}

// Seven integer registers used, so the 16-byte aggregate goes on the stack.
int64_t c_exhaust(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, int64_t g, S16 s, int64_t h) {
	return a + b + c + d + e + f + g + s.a * 100 + s.b * 1000 + h * 10000;
}
// Floating registers exhausted by HFAs: the last one goes on the stack.
double c_hfa_exhaust(H4 a, H3 b, H2 c, double d) {
	return a.a + a.d + b.x + b.z + c.x + c.y + d;
}
// The callee may modify its copy of an indirect argument.
int64_t c_modify(S40 x) { x.v[0] = 999; return x.v[0] + x.v[4]; }

// Callbacks into Odin.
extern S12 odin_s12(S12 x);
extern H3 odin_h3(H3 x, float k);
extern S40 odin_s40(int64_t base);
extern Mixed odin_mixed(Mixed a, Mixed b);
extern int64_t odin_many(S16 a, S16 b, S16 c, S16 d, S8 e);

void c_drive(void) {
	S12 r = odin_s12((S12){1, 2, 3});
	printf("C: s12 %d %d %d\n", r.a, r.b, r.c);
	H3 h = odin_h3((H3){1.5f, 2.5f, 3.5f}, 2.0f);
	printf("C: h3 %.2f %.2f %.2f\n", h.x, h.y, h.z);
	S40 s = odin_s40(7);
	printf("C: s40 %lld %lld\n", (long long)s.v[0], (long long)s.v[4]);
	Mixed m = odin_mixed((Mixed){3, 0.5f}, (Mixed){4, 0.25f});
	printf("C: mixed %d %.2f\n", m.a, m.b);
	printf("C: many %lld\n", (long long)odin_many((S16){1, 2}, (S16){3, 4}, (S16){5, 6}, (S16){7, 8}, (S8){9, 10}));
}
