// Tests recursion: fib, ackermann (small inputs), gcd, power, factorial, tree-recursive counting, deep recursion.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

fib :: proc(n: i32) -> i32 {
	if n < 2 { return n }
	return fib(n - 1) + fib(n - 2)
}

ack :: proc(m, n: u64) -> u64 {
	if m == 0 { return n + 1 }
	if n == 0 { return ack(m - 1, 1) }
	return ack(m - 1, ack(m, n - 1))
}

gcd :: proc(a, b: i64) -> i64 {
	if b == 0 { return a }
	return gcd(b, a % b)
}

pow_mod :: proc(base, exp, m: u64) -> u64 {
	if exp == 0 { return 1 % m }
	half := pow_mod(base, exp / 2, m)
	r := half * half % m
	if exp % 2 == 1 { r = r * (base % m) % m }
	return r
}

fact :: proc(n: u64) -> u64 {
	return 1 if n <= 1 else n * fact(n - 1)
}

depth :: proc(n: int) -> int {
	if n == 0 { return 0 }
	return 1 + depth(n - 1)
}

// number of ways to make `amount` from coins 1, 5, 10, 25 using coin index >= k
ways :: proc(amount: i32, k: i32) -> i64 {
	if amount == 0 { return 1 }
	if amount < 0 || k > 3 { return 0 }
	coin: i32 = 1
	switch k {
	case 1: coin = 5
	case 2: coin = 10
	case 3: coin = 25
	}
	return ways(amount - coin, k) + ways(amount, k + 1)
}

hanoi_moves :: proc(n: u32, from, to, via: u8) -> u32 {
	if n == 0 { return 0 }
	m := hanoi_moves(n - 1, from, via, to)
	if n == 3 { printf("move disk 3 %c->%c\n", from, to) }
	return m + 1 + hanoi_moves(n - 1, via, to, from)
}

main :: proc() {
	for i: i32 = 0; i <= 25; i += 5 {
		printf("fib(%d)=%d\n", i, fib(i))
	}
	for m: u64 = 0; m <= 3; m += 1 {
		for n: u64 = 0; n <= 3; n += 1 {
			printf("ack(%llu,%llu)=%llu ", m, n, ack(m, n))
		}
		printf("\n")
	}
	printf("gcd: %lld %lld %lld %lld\n", gcd(1071, 462), gcd(-48, 18), gcd(17, 0), gcd(9223372036854775807, 3))
	printf("pow_mod: %llu %llu\n", pow_mod(2, 62, 1000000007), pow_mod(123456789, 987654321, 998244353))
	printf("fact(20)=%llu fact(25)=%llu\n", fact(20), fact(25))
	printf("depth=%lld\n", depth(10000))
	printf("ways(100)=%lld\n", ways(100, 0))
	printf("hanoi(5)=%u\n", hanoi_moves(5, 'A', 'C', 'B'))
}
