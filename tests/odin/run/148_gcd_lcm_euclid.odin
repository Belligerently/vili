// Tests iterative gcd/lcm, binary gcd, extended Euclid (results via globals), modular inverse, and coprime counting.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

gcd :: proc(a, b: u64) -> u64 {
	x, y := a, b
	for y != 0 {
		x, y = y, x % y
	}
	return x
}

binary_gcd :: proc(a, b: u64) -> u64 {
	if a == 0 { return b }
	if b == 0 { return a }
	x, y := a, b
	shift: u32 = 0
	for (x | y) & 1 == 0 {
		x >>= 1
		y >>= 1
		shift += 1
	}
	for x & 1 == 0 { x >>= 1 }
	for y != 0 {
		for y & 1 == 0 { y >>= 1 }
		if x > y { x, y = y, x }
		y -= x
	}
	return x << shift
}

lcm :: proc(a, b: u64) -> u64 { return a / gcd(a, b) * b }

ext_x: i64
ext_y: i64

// returns g and stores x, y with a*x + b*y = g in globals
ext_gcd :: proc(a, b: i64) -> i64 {
	old_r, r := a, b
	old_s, s := i64(1), i64(0)
	old_t, t := i64(0), i64(1)
	for r != 0 {
		q := old_r / r
		old_r, r = r, old_r - q * r
		old_s, s = s, old_s - q * s
		old_t, t = t, old_t - q * t
	}
	ext_x, ext_y = old_s, old_t
	return old_r
}

mod_inverse :: proc(a, m: i64) -> i64 {
	g := ext_gcd(a, m)
	if g != 1 { return -1 }
	return ext_x %% m
}

main :: proc() {
	printf("gcd: %llu %llu %llu %llu\n", gcd(48, 18), gcd(0, 5), gcd(17, 13), gcd(1 << 40, 1 << 20 * 3))
	mism := 0
	for a: u64 = 0; a < 200; a += 3 {
		for b: u64 = 0; b < 200; b += 5 {
			if gcd(a, b) != binary_gcd(a, b) { mism += 1 }
		}
	}
	printf("binary gcd mismatches=%lld\n", mism)
	l: u64 = 1
	for k: u64 = 1; k <= 20; k += 1 { l = lcm(l, k) }
	printf("lcm(1..20)=%llu\n", l)
	g := ext_gcd(240, 46)
	printf("ext_gcd(240,46)=%lld x=%lld y=%lld check=%lld\n", g, ext_x, ext_y, 240 * ext_x + 46 * ext_y)
	g = ext_gcd(-35, 15)
	printf("ext_gcd(-35,15)=%lld x=%lld y=%lld\n", g, ext_x, ext_y)
	printf("inv: %lld %lld %lld %lld\n", mod_inverse(3, 11), mod_inverse(10, 17), mod_inverse(6, 9), mod_inverse(123456789, 1000000007))
	// Euler's totient by counting coprimes
	for n: u64 = 1; n <= 12; n += 1 {
		phi := 0
		for k: u64 = 1; k <= n; k += 1 {
			if gcd(n, k) == 1 { phi += 1 }
		}
		printf("phi(%llu)=%lld ", n, phi)
	}
	printf("\n")
}
