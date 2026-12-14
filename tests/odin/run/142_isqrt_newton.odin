// Tests integer square root by Newton's method and by bit-by-bit method on u64, checked against each other.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

isqrt_newton :: proc(n: u64) -> u64 {
	if n < 2 { return n }
	x := n
	y := (x + 1) / 2
	if n == 0xFFFF_FFFF_FFFF_FFFF { y = 0x8000_0000_0000_0000 }
	for y < x {
		x = y
		y = (x + n / x) / 2
	}
	return x
}

isqrt_bits :: proc(n: u64) -> u64 {
	rem := n
	root: u64 = 0
	bit: u64 = 1 << 62
	for bit > rem { bit >>= 2 }
	for bit != 0 {
		if rem >= root + bit {
			rem -= root + bit
			root = (root >> 1) + bit
		} else {
			root >>= 1
		}
		bit >>= 2
	}
	return root
}

main :: proc() {
	for n: u64 = 0; n <= 20; n += 1 {
		printf("%llu ", isqrt_newton(n))
	}
	printf("\n")
	mismatches := 0
	for n: u64 = 0; n < 100000; n += 7 {
		if isqrt_newton(n) != isqrt_bits(n) { mismatches += 1 }
	}
	printf("mismatches=%lld\n", mismatches)
	big: u64 = 0xFFFF_FFFF_FFFF_FFFF
	printf("isqrt(max)=%llu %llu\n", isqrt_newton(big), isqrt_bits(big))
	printf("isqrt(10^18)=%llu isqrt(10^18-1)=%llu\n", isqrt_newton(1000000000000000000), isqrt_bits(999999999999999999))
	sq: u64 = 4294967295
	printf("isqrt(sq*sq)=%llu isqrt(sq*sq-1)=%llu\n", isqrt_newton(sq * sq), isqrt_newton(sq * sq - 1))
	// perfect squares counted by isqrt
	perfect := 0
	for n: u64 = 1; n <= 10000; n += 1 {
		r := isqrt_bits(n)
		if r * r == n { perfect += 1 }
	}
	printf("perfect squares <= 10000: %lld\n", perfect)
}
