// Tests untyped integer/float/rune/bool constants, constant folding with large intermediates, and default typing.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

N :: 10
M :: N * N + 5
BIG :: 1 << 62
HUGE_INTERMEDIATE :: (1 << 100) >> 90       // folds at high precision before fitting
NEG :: -(1 << 63)
PI :: 3.14159265358979
TAU :: PI * 2
HALF :: 1 / 2                                // integer division of untyped ints
HALF_F :: 1.0 / 2
RATIO :: 7 / 2.0
CH :: 'A'
NEXT_CH :: CH + 2
FLAG :: N > 5 && M < 1000
MASK :: 0x1234 &~ 0xFF | 0x0F
MIXED :: 10 + 'a'
SHIFTED :: 0xFF << 4 >> 2
DIVMOD :: -7 / 2
REM :: -7 % 2
FLOORMOD :: -7 %% 2

main :: proc() {
	printf("N=%lld M=%lld BIG=%lld\n", N, M, BIG)
	printf("HUGE_INTERMEDIATE=%lld NEG=%lld\n", HUGE_INTERMEDIATE, NEG)
	printf("PI=%.14f TAU=%.14f\n", PI, TAU)
	printf("HALF=%lld HALF_F=%f RATIO=%f\n", HALF, HALF_F, RATIO)
	printf("CH=%c NEXT_CH=%c\n", CH, NEXT_CH)
	printf("FLAG=%d MASK=%lld MIXED=%lld SHIFTED=%lld\n", FLAG, MASK, MIXED, SHIFTED)
	printf("DIVMOD=%lld REM=%lld FLOORMOD=%lld\n", DIVMOD, REM, FLOORMOD)
	// untyped constants adopt the type of the other operand
	a: u8 = 250
	b := a + N            // u8
	c: i16 = M * 300      // fits in i16
	d: f32 = PI
	e := PI               // f64
	f: f64 = N            // integer constant as float
	g: i64 = 1e15         // integral float constant as integer
	printf("b=%u c=%d d=%.7f e=%.15f f=%f g=%lld\n", b, c, d, e, f, g)
	// local constants
	K :: 3
	L :: K * K * K
	printf("K=%lld L=%lld\n", K, L)
	x := 0
	for i in 0..<L {
		x += i * K
	}
	printf("x=%lld\n", x)
	// constant expressions in conditions are folded
	if N * 2 == 20 && !(N > 100) {
		printf("const cond ok\n")
	}
	// large unsigned constant
	U :: 0xFFFF_FFFF_FFFF_FFFF
	uu: u64 = U
	printf("U=%llu U/3=%llu\n", uu, u64(U / 3))
	FOLD :: (1 << 64) - 1
	printf("FOLD==U %d\n", FOLD == U)
	F_EXP :: 1e10 / 1e5                  // exponent literals without a point are untyped integers
	printf("F_EXP=%lld float small=%e\n", F_EXP, 1e-300 * 1e-10)
}
