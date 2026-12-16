// C side of abi_i128 (M5): 128-bit integers across the Darwin arm64 C ABI, in both
// directions. Clang on Darwin passes an __int128 in the next two general registers with no
// even-pair rounding (it may start in an odd register), and on the stack 16-byte aligned
// when fewer than two registers remain (the last register is then skipped).
#include <stdint.h>
#include <stdio.h>

typedef __int128 i128;
typedef unsigned __int128 u128;
typedef struct { i128 v; } W128;
typedef struct { int64_t a; u128 b; } P128;

static void show(const char *tag, u128 v) {
	printf("C: %s %016llx %016llx\n", tag, (unsigned long long)(v >> 64), (unsigned long long)v);
}

// i128 starting in x0, x1 (odd), x6 and on the stack after x7 was left free.
i128 c_first(i128 a, int64_t k) { show("first", (u128)a); return a * k; }
i128 c_odd(int64_t k, i128 a) { show("odd", (u128)a); return a + k; }
u128 c_x6(int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, u128 b) {
	show("x6", b);
	return b ^ (u128)(a0 + a1 + a2 + a3 + a4 + a5);
}
i128 c_stack(int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6, i128 b, int64_t after) {
	show("stack", (u128)b);
	return b - (a0 + a1 + a2 + a3 + a4 + a5 + a6) + after;
}
// Two in a row, the second starting in an odd register, plus stack ones.
u128 c_pairs(int64_t k, u128 a, u128 b, u128 c, u128 d) {
	show("pairs a", a); show("pairs b", b); show("pairs c", c); show("pairs d", d);
	return a + b + c + d + (u128)k;
}
// A struct whose only member is 16-byte aligned, and a 24-byte struct (passed by address).
W128 c_wrap(int64_t k, W128 w) { show("wrap", (u128)w.v); W128 r = {w.v << 1}; (void)k; return r; }
P128 c_p128(P128 p) { show("p128", p.b); P128 r = {p.a + 1, p.b + 1}; return r; }

// Odin callbacks with the same shapes.
extern i128 odin_odd(int64_t k, i128 a);
extern u128 odin_stack(int64_t a0, int64_t a1, int64_t a2, int64_t a3, int64_t a4, int64_t a5, int64_t a6, u128 b, int64_t after);
extern i128 odin_pairs(int64_t k, i128 a, i128 b, i128 c);

void c_drive(void) {
	i128 big = ((i128)0x0123456789abcdefLL << 64) | (u128)0xfedcba9876543210ULL;
	show("cb odd", (u128)odin_odd(3, big));
	show("cb stack", odin_stack(1, 2, 3, 4, 5, 6, 7, (u128)big, 1000));
	show("cb pairs", (u128)odin_pairs(-1, big, -big, big >> 3));
}
