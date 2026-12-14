// Tests mutual recursion (is_even/is_odd, Hofstadter F/M sequences, ping/pong tracing, split collatz), declared in any order.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	for n: u32 = 0; n <= 10; n += 1 {
		printf("%u:%d%d ", n, is_even(n), is_odd(n))
	}
	printf("\n")
	printf("is_even(9999)=%d is_odd(9999)=%d\n", is_even(9999), is_odd(9999))
	printf("F:")
	for n: i32 = 0; n < 20; n += 1 { printf(" %d", hof_f(n)) }
	printf("\nM:")
	for n: i32 = 0; n < 20; n += 1 { printf(" %d", hof_m(n)) }
	printf("\n")
	printf("ping(10)=%d\n", ping(10))
	printf("collatz_a(27)=%d\n", collatz_even(27, 0))
}

is_even :: proc(n: u32) -> bool {
	if n == 0 { return true }
	return is_odd(n - 1)
}

is_odd :: proc(n: u32) -> bool {
	if n == 0 { return false }
	return is_even(n - 1)
}

hof_f :: proc(n: i32) -> i32 {
	if n == 0 { return 1 }
	return n - hof_m(hof_f(n - 1))
}

hof_m :: proc(n: i32) -> i32 {
	if n == 0 { return 0 }
	return n - hof_f(hof_m(n - 1))
}

ping :: proc(n: i32) -> i32 {
	if n <= 0 { return 0 }
	printf("ping%d ", n)
	return 1 + pong(n - 1)
}

pong :: proc(n: i32) -> i32 {
	if n <= 0 { return 0 }
	printf("pong%d ", n)
	return 10 + ping(n - 2)
}

// collatz steps split across two procedures
collatz_even :: proc(n: i64, steps: i32) -> i32 {
	if n == 1 { return steps }
	if n % 2 == 1 { return collatz_odd(n, steps) }
	return collatz_even(n / 2, steps + 1)
}

collatz_odd :: proc(n: i64, steps: i32) -> i32 {
	return collatz_even(3 * n + 1, steps + 1)
}
