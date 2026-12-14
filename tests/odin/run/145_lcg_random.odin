// Tests deterministic pseudo-random generators: 64-bit LCG, 32-bit LCG, xorshift64, with histogram and range reduction.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

state64: u64 = 42
state32: u32 = 12345
xs: u64 = 88172645463325252

lcg64 :: proc() -> u64 {
	state64 = state64 * 6364136223846793005 + 1442695040888963407
	return state64
}

lcg32 :: proc() -> u32 {
	state32 = state32 * 1103515245 + 12345
	return (state32 >> 16) & 0x7FFF
}

xorshift :: proc() -> u64 {
	xs ~= xs << 13
	xs ~= xs >> 7
	xs ~= xs << 17
	return xs
}

main :: proc() {
	printf("lcg64:")
	for i := 0; i < 5; i += 1 { printf(" %llu", lcg64()) }
	printf("\nlcg32:")
	for i := 0; i < 10; i += 1 { printf(" %u", lcg32()) }
	printf("\nxorshift:")
	for i := 0; i < 5; i += 1 { printf(" %llx", xorshift()) }
	printf("\n")
	// histogram of dice rolls without arrays: six counters
	c1, c2, c3, c4, c5, c6 := 0, 0, 0, 0, 0, 0
	for i := 0; i < 60000; i += 1 {
		roll := (lcg64() >> 33) % 6 + 1
		switch roll {
		case 1: c1 += 1
		case 2: c2 += 1
		case 3: c3 += 1
		case 4: c4 += 1
		case 5: c5 += 1
		case 6: c6 += 1
		}
	}
	printf("dice: %lld %lld %lld %lld %lld %lld\n", c1, c2, c3, c4, c5, c6)
	// monte carlo pi with xorshift (deterministic)
	inside := 0
	N :: 200000
	for i := 0; i < N; i += 1 {
		x := f64(xorshift() >> 11) / 9007199254740992.0
		y := f64(xorshift() >> 11) / 9007199254740992.0
		if x * x + y * y <= 1 { inside += 1 }
	}
	printf("inside=%lld pi~%.5f\n", inside, 4 * f64(inside) / f64(N))
	// signed range reduction with %% on negative values
	s: i64 = 0
	for i := 0; i < 1000; i += 1 {
		v := i64(lcg64())
		s += v %% 100 - 50
	}
	printf("signed sum=%lld\n", s)
}
