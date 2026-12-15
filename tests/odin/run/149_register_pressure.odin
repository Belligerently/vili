// Register pressure: right-nested expressions keep about 30 values live at once (more
// than the native backend's allocatable registers), so values are evicted to stack slots,
// including at global loads and around calls (M3A regression test for eviction).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

g0: i64 = 3
g1: i64 = 10
g2: i64 = 17
g3: i64 = 24
g4: i64 = 31
g5: i64 = 38
g6: i64 = 45
g7: i64 = 52
g8: i64 = 59
g9: i64 = 66
g10: i64 = 73
g11: i64 = 80
g12: i64 = 87
g13: i64 = 94
g14: i64 = 101
g15: i64 = 108
g16: i64 = 115
g17: i64 = 122
g18: i64 = 129
g19: i64 = 136
g20: i64 = 143
g21: i64 = 150
g22: i64 = 157
g23: i64 = 164
g24: i64 = 171
g25: i64 = 178
g26: i64 = 185
g27: i64 = 192
g28: i64 = 199
g29: i64 = 206
g30: i64 = 213
g31: i64 = 220
h0: f64 = 0.5
h1: f64 = 1.5
h2: f64 = 2.5
h3: f64 = 3.5
h4: f64 = 4.5
h5: f64 = 5.5
h6: f64 = 6.5
h7: f64 = 7.5
h8: f64 = 8.5
h9: f64 = 9.5
h10: f64 = 10.5
h11: f64 = 11.5
h12: f64 = 12.5
h13: f64 = 13.5
h14: f64 = 14.5
h15: f64 = 15.5
h16: f64 = 16.5
h17: f64 = 17.5
h18: f64 = 18.5
h19: f64 = 19.5
h20: f64 = 20.5
h21: f64 = 21.5
h22: f64 = 22.5
h23: f64 = 23.5
h24: f64 = 24.5
h25: f64 = 25.5

f :: proc(x: i64) -> i64 {
	g0 += 1
	return x * 3 + g0
}

main :: proc() {
	a: i64 = 11
	b: i64 = -5
	r1 := g0 + (g1 ~ (g2 - (g3 * (g4 + (g5 ~ (g6 - (g7 * (g8 + (g9 ~ (g10 - (g11 * (g12 + (g13 ~ (g14 - (g15 * (g16 + (g17 ~ (g18 - (g19 * (g20 + (g21 ~ (g22 - (g23 * (g24 + (g25 ~ (g26 - (g27 * (g28 + (g29 ~ (g30 - (g31)))))))))))))))))))))))))))))))
	printf("r1=%lld\n", r1)
	r2 := b - (g1 + (g2 ~ (a - (g4 + (g5 ~ (b - (g7 + (g8 ~ (a - (g10 + (g11 ~ (b - (g13 + (g14 ~ (a - (g16 + (g17 ~ (b - (g19 + (g20 ~ (a - (g22 + (g23 ~ (b - (g25 + (g26 ~ (a - (g28 + (g29)))))))))))))))))))))))))))))
	printf("r2=%lld\n", r2)
	r3 := f(0) + (g1 ~ (g2 + (g3 ~ (f(4) + (g5 ~ (g6 + (g7 ~ (f(8) + (g9 ~ (g10 + (g11 ~ (f(12) + (g13 ~ (g14 + (g15 ~ (f(16) + (g17 ~ (g18 + (g19 ~ (f(20) + (g21 ~ (g22 + (g23 ~ (f(24) + (g25 ~ (g26 + (g27)))))))))))))))))))))))))))
	printf("r3=%lld\n", r3)
	x := h0 + (h1 * (h2 - (h3 + (h4 * (h5 - (h6 + (h7 * (h8 - (h9 + (h10 * (h11 - (h12 + (h13 * (h14 - (h15 + (h16 * (h17 - (h18 + (h19 * (h20 - (h21 + (h22 * (h23 - (h24 + (h25)))))))))))))))))))))))))
	printf("x=%.6f\n", x)
	for i in 0 ..< 3 {
		a = a * 31 + i64(i)
		r1 = g0 + (g1 ~ (g2 - (g3 * (g4 + (a ~ (g6 - (g7 * (g8 + (g9 ~ (g10 - (g11 * (g12 + (g13 ~ (g14 - (g15 * (g16 + (g17 ~ (g18 - (g19 * (g20 + (g21 ~ (g22 - (g23 * (g24 + (g25 ~ (g26 - (g27 * (g28 + (g29 ~ (g30 - (g31)))))))))))))))))))))))))))))))
		printf("loop %d: %lld\n", i, r1)
	}
}
