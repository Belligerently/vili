// Tests primes by trial division: counting, nth prime, twin primes, prime factorization printing, Mersenne check.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

is_prime :: proc(n: u64) -> bool {
	if n < 2 { return false }
	if n < 4 { return true }
	if n % 2 == 0 || n % 3 == 0 { return false }
	for i: u64 = 5; i * i <= n; i += 6 {
		if n % i == 0 || n % (i + 2) == 0 { return false }
	}
	return true
}

factorize :: proc(n: u64) {
	printf("%llu =", n)
	m := n
	first := true
	for p: u64 = 2; p * p <= m; p += 1 {
		for m % p == 0 {
			if first { printf(" %llu", p) } else { printf(" * %llu", p) }
			first = false
			m /= p
		}
	}
	if m > 1 {
		if first { printf(" %llu", m) } else { printf(" * %llu", m) }
	}
	printf("\n")
}

main :: proc() {
	count := 0
	for n: u64 = 0; n < 10000; n += 1 {
		if is_prime(n) { count += 1 }
	}
	printf("primes below 10000: %lld\n", count)
	nth := 0
	p: u64 = 1
	for nth < 1000 {
		p += 1
		if is_prime(p) { nth += 1 }
	}
	printf("1000th prime: %llu\n", p)
	twins := 0
	for n: u64 = 3; n < 5000; n += 2 {
		if is_prime(n) && is_prime(n + 2) { twins += 1 }
	}
	printf("twin pairs below 5000: %lld\n", twins)
	factorize(360)
	factorize(9973)
	factorize(600851475143)
	factorize(1 << 20)
	factorize(999999000001)
	for e: u32 = 2; e < 32; e += 1 {
		m := (u64(1) << e) - 1
		if is_prime(m) { printf("M%u ", e) }
	}
	printf("\n")
	printf("big prime check: %d %d\n", is_prime(1000000007), is_prime(1000000007 * 3))
}
