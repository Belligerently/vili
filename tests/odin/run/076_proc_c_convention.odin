// Tests Odin-defined proc "c" procedures called from Odin: scalar args/results, recursion, calls between conventions.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

c_fib :: proc "c" (n: i32) -> i32 {
	if n < 2 { return n }
	return c_fib(n - 1) + c_fib(n - 2)
}

c_mix :: proc "c" (a: i64, b: f64, c: u8, d: f32) -> f64 {
	return f64(a) * b + f64(c) - f64(d)
}

c_void :: proc "c" (x: i32) {
	printf("c_void got %d\n", x)
}

c_calls_odin :: proc "c" (x: i32) -> i32 {
	// a "c" procedure may call other "c" procedures and foreign procedures
	return c_fib(x) * 2
}

odin_calls_c :: proc(x: i32) -> i32 {
	return c_calls_odin(x) + 1
}

c_u64 :: proc "c" (x: u64) -> u64 { return x * 0x9E37_79B9_7F4A_7C15 }
c_f32 :: proc "c" (x: f32) -> f32 { return x * x - 0.5 }
c_bool :: proc "c" (x: i32) -> bool { return x % 2 == 0 }
c_i16 :: proc "c" (x: i16) -> i16 { return -x }

main :: proc() {
	printf("c_fib(20)=%d\n", c_fib(20))
	printf("c_mix=%f\n", c_mix(-3, 2.5, 200, 0.25))
	c_void(42)
	printf("odin_calls_c(15)=%d\n", odin_calls_c(15))
	printf("c_u64=%llu\n", c_u64(12345))
	printf("c_f32=%f\n", c_f32(1.5))
	printf("c_bool: %d %d\n", c_bool(4), c_bool(7))
	printf("c_i16: %d %d\n", c_i16(-32768), c_i16(123))
	sum: i32 = 0
	for i: i32 = 0; i < 10; i += 1 {
		sum += c_fib(i) if c_bool(i) else -c_fib(i)
	}
	printf("sum=%d\n", sum)
}
