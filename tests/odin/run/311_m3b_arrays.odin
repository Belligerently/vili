// M3B: fixed arrays: indexing, copies, by-value parameters, `[?]` and index designators,
// arrays of structs, nested arrays, `for in` by value and by reference, `len`.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

V :: struct { x, y: i32 }

total :: proc(a: [6]int) -> int {
	t := 0
	for v, i in a { t += v * (i + 1) }
	return t
}
scale :: proc(a: [3]f32, k: f32) -> [3]f32 {
	r := a
	for &v in r { v *= k }
	return r
}
grid_sum :: proc(g: ^[3][4]i16) -> int {
	t := 0
	for row in g {
		for v in row { t += int(v) }
	}
	return t
}

main :: proc() {
	a := [6]int{1, 2, 3, 4, 5, 6}
	b := a
	b[0] = 100
	printf("%d %d %d %d\n", a[0], b[0], total(a), total(b))
	c := [?]int{9, 8, 7}
	printf("len %d %d\n", len(c), len(a))
	d := [8]u8{2 = 5, 6 = 9}
	for v, i in d { printf("%d:%d ", i, v) }
	printf("\n")
	s := scale({1, 2, 3}, 0.5)
	printf("%.2f %.2f %.2f\n", s[0], s[1], s[2])
	vs: [4]V
	for &v, i in vs {
		v.x = i32(i)
		v.y = i32(i * i)
	}
	vs[2].y += 100
	for v in vs { printf("(%d,%d) ", v.x, v.y) }
	printf("\n")
	g: [3][4]i16
	for i in 0..<3 {
		for j in 0..<4 { g[i][j] = i16(i * 10 + j) }
	}
	printf("grid %d %d\n", grid_sum(&g), g[2][3])
	// Indices of every integer type.
	k: u8 = 3
	m: i64 = 1
	printf("%d %d\n", a[k], a[m])
	// Array of arrays copy and compare-by-element.
	h := g
	h[1][1] = -1
	printf("%d %d\n", g[1][1], h[1][1])
	pa := &a
	pa[5] = 60
	pa^[4] = 50
	printf("%d %d\n", a[4], a[5])
}
