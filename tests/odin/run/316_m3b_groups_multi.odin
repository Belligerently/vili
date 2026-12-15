// M3B: procedure groups, multiple results (registers, out-pointers, aggregates), named
// results, forwarding `return f()`, parallel assignment.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

V2 :: struct { x, y: f32 }
Big :: struct { a, b, c, d: i64 }

add_int :: proc(a, b: int) -> int { return a + b }
add_f :: proc(a, b: f64) -> f64 { return a + b }
add_v :: proc(a, b: V2) -> V2 { return {a.x + b.x, a.y + b.y} }
add_one :: proc(a: int) -> int { return a + 1 }
add :: proc{add_int, add_f, add_v, add_one}

divmod :: proc(a, b: int) -> (q: int, r: int) {
	q = a / b
	r = a % b
	return
}
three :: proc(x: i64) -> (i64, f64, bool) { return x, f64(x) / 2, x > 0 }
pair_big :: proc(n: i64) -> (Big, Big) { return {n, n + 1, n + 2, n + 3}, {-n, -n - 1, -n - 2, -n - 3} }
mixed :: proc(n: i32) -> (V2, i32, Big) { return {f32(n), f32(-n)}, n * n, {1, 2, 3, i64(n)} }
fwd :: proc(a, b: int) -> (int, int) { return divmod(a, b) }
flags :: proc(n: int) -> (int, bool) { return n * 2, n % 2 == 0 }

main :: proc() {
	v := add(V2{1, 2}, V2{0.5, 0.25})
	printf("%d %.2f %.2f %.2f %d\n", add(2, 3), add(1.5, 2.25), v.x, v.y, add(41))
	q, r := divmod(47, 5)
	printf("%d %d\n", q, r)
	a, b, c := three(-9)
	printf("%lld %.1f %d\n", a, b, c)
	x, y := pair_big(10)
	printf("%lld %lld %lld %lld\n", x.a, x.d, y.b, y.c)
	m, sq, bg := mixed(7)
	printf("%.1f %.1f %d %lld\n", m.x, m.y, sq, bg.d)
	f1, f2 := fwd(-17, 5)
	printf("%d %d\n", f1, f2)
	d, e := flags(21)
	printf("%d %d\n", d, e)
	d, e = flags(10)
	printf("%d %d\n", d, e)
	s, t := 1, 2
	s, t = t, s
	printf("%d %d\n", s, t)
	arr := [3]int{1, 2, 3}
	arr[0], arr[2] = arr[2], arr[0]
	printf("%d %d %d\n", arr[0], arr[1], arr[2])
	_, only := divmod(9, 4)
	printf("%d\n", only)
}
