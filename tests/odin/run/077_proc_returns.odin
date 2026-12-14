// Tests procedures with early returns from loops/switches, void procedures with bare return, and results used as arguments.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

first_divisor :: proc(n: u64) -> u64 {
	for d: u64 = 2; d * d <= n; d += 1 {
		if n % d == 0 { return d }
	}
	return n
}

sign_name :: proc(x: i32) -> u8 {
	switch {
	case x < 0: return '-'
	case x > 0: return '+'
	}
	return '0'
}

report :: proc(x: i32) {
	if x < 0 {
		printf("negative, skipping\n")
		return
	}
	for i: i32 = 0; ; i += 1 {
		if i * i >= x {
			printf("ceil_sqrt(%d)=%d\n", x, i)
			return
		}
	}
}

nested_return :: proc(n: i32) -> i32 {
	for i: i32 = 0; i < 10; i += 1 {
		for j: i32 = 0; j < 10; j += 1 {
			if i * j == n { return i * 100 + j }
		}
	}
	return -1
}

ident :: proc(x: f64) -> f64 { return x }
add :: proc(a, b: f64) -> f64 { return a + b }

main :: proc() {
	printf("first_divisor: %llu %llu %llu %llu\n", first_divisor(91), first_divisor(97), first_divisor(1000000007 * 3), first_divisor(4))
	printf("sign: %c %c %c\n", sign_name(-5), sign_name(0), sign_name(5))
	report(-1)
	report(0)
	report(50)
	report(1000000)
	printf("nested: %d %d %d\n", nested_return(42), nested_return(0), nested_return(97))
	printf("compose: %f\n", add(ident(1.5), add(ident(2.25), ident(-0.75))))
}
