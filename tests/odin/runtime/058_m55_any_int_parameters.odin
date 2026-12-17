package main

// M5.5: `#any_int` parameters accept any integer argument (stdlib survey).
import "core:fmt"
import "core:time"
E :: enum u8 { A, B = 200 }
f :: proc(#any_int a, b: i64) -> i64 { return a + b }
g :: proc "contextless" (#any_int year, #any_int month: i64, #any_int d := i64(0)) -> i64 { return year * 100 + month + d }
h :: proc(#any_int x: u8) -> u8 { return x }
k :: proc{k_u32, k_str}
k_u32 :: proc(a, b: u32, #any_int c: u32) -> u32 { return a + b + c }
k_str :: proc(s: string) -> u32 { return u32(len(s)) }
main :: proc() {
	x: i32 = -5
	y: u8 = 250
	fmt.println(f(1, u8(2)), f(x, y), f(E.B, 3), g(2026, u16(12)), g(y, x, i8(-1)), h(300 - 100), h(y))
	fmt.println(k(1, 2, u8(3)), k(u32(7), 8, i64(9)), k("abc"))
	t, ok := time.components_to_time(2026, u8(12), 16, 10, 0, 0)
	fmt.println(ok, time.time_to_unix(t))
	buf := make([]int, i32(3))
	n: u16 = 2
	d := make([dynamic]f32, n, i8(5))
	fmt.println(len(buf), len(d), cap(d))
}
