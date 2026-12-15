// M3B: structs: nested fields, copies, assignment through pointers, by-value parameters and
// results of every ABI class (1..40 bytes, HFAs), #packed and #align layouts.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

S1 :: struct { a: u8 }
S3 :: struct { a, b, c: u8 }
S8 :: struct { a: i32, b: i32 }
S12 :: struct { a, b, c: i32 }
S16 :: struct { a: i64, b: i64 }
S24 :: struct { a: i64, b: f64, c: i64 }
S40 :: struct { a: [5]i64 }
H2 :: struct { x, y: f32 }
H3 :: struct { x, y, z: f32 }
H4 :: struct { a, b, c, d: f64 }
Mixed :: struct { a: u8, b: f32 }
Inner :: struct { x: i16, y: i64 }
Outer :: struct { tag: u8, inn: Inner, arr: [3]i32, last: bool }
P :: struct #packed { a: u8, b: i32, c: u16 }
A :: struct #align(16) { a: u8 }

mk1 :: proc(v: u8) -> S1 { return S1{v} }
mk3 :: proc(v: u8) -> S3 { return S3{v, v + 1, v + 2} }
mk8 :: proc(v: i32) -> S8 { return S8{a = v, b = -v} }
mk12 :: proc(v: i32) -> S12 { return {v, v * 2, v * 3} }
mk16 :: proc(v: i64) -> S16 { return {v, v << 20} }
mk24 :: proc(v: i64) -> S24 { return {v, f64(v) / 4, -v} }
mk40 :: proc(v: i64) -> (r: S40) {
	for i in 0..<5 { r.a[i] = v * i64(i + 1) }
	return
}
mkh2 :: proc(v: f32) -> H2 { return {v, v * 2} }
mkh3 :: proc(v: f32) -> H3 { return {v, v + 1, v + 2} }
mkh4 :: proc(v: f64) -> H4 { return {v, -v, v * v, 1 / v} }

sum1 :: proc(s: S1) -> int { return int(s.a) }
sum3 :: proc(s: S3) -> int { return int(s.a) + int(s.b) * 10 + int(s.c) * 100 }
sum8 :: proc(s: S8) -> int { return int(s.a) * 1000 + int(s.b) }
sum12 :: proc(s: S12) -> int { return int(s.a + s.b + s.c) }
sum16 :: proc(s: S16) -> i64 { return s.a ~ s.b }
sum24 :: proc(s: S24) -> f64 { return f64(s.a) + s.b + f64(s.c) }
sum40 :: proc(s: S40) -> i64 {
	t: i64
	for v in s.a { t += v }
	return t
}
sumh :: proc(a: H2, b: H3, c: H4) -> f64 { return f64(a.x + a.y + b.x + b.y + b.z) + c.a + c.b + c.c + c.d }
summ :: proc(m: Mixed) -> f32 { return f32(m.a) + m.b }

// Many aggregate arguments exhaust the registers (some go on the stack).
many :: proc(a: S16, b: S16, c: S16, d: S16, e: S8, f: H4, g: H4, h: H2) -> f64 {
	return f64(a.a + b.b + c.a + d.b + i64(e.a)) + f.a + g.d + f64(h.y)
}

bump :: proc(o: ^Outer) {
	o.tag += 1
	o.inn.y *= 3
	o.arr[1] = -o.arr[1]
	o^.last = !o.last
}

main :: proc() {
	printf("%d %d %d %d\n", sum1(mk1(7)), sum3(mk3(1)), sum8(mk8(5)), sum12(mk12(4)))
	printf("%lld %.3f %lld\n", sum16(mk16(3)), sum24(mk24(10)), sum40(mk40(2)))
	printf("%.4f %.2f\n", sumh(mkh2(1.5), mkh3(0.25), mkh4(2)), summ(Mixed{3, 0.5}))
	printf("%.3f\n", many(mk16(1), mk16(2), mk16(3), mk16(4), mk8(9), mkh4(4), mkh4(8), mkh2(3)))

	o := Outer{tag = 1, inn = {x = -2, y = 5}, arr = {10, 20, 30}, last = true}
	p := o // copy
	bump(&o)
	printf("o: %d %d %lld %d %d %d %d\n", o.tag, o.inn.x, o.inn.y, o.arr[0], o.arr[1], o.arr[2], o.last)
	printf("p: %d %d %lld %d %d %d %d\n", p.tag, p.inn.x, p.inn.y, p.arr[0], p.arr[1], p.arr[2], p.last)
	q := &p
	q.inn = o.inn
	q.arr = o.arr
	printf("p2: %lld %d\n", p.inn.y, p.arr[1])

	printf("sizes: %d %d %d %d %d %d\n", size_of(S3), size_of(Outer), align_of(Outer), size_of(P), align_of(P), size_of(A))
	printf("offsets: %d %d %d %d %d\n", offset_of(Outer, inn), offset_of(Outer, arr), offset_of(Outer, last), offset_of(P, b), offset_of(P, c))
	pk := P{1, -100000, 65535}
	pk.b += 1
	printf("packed: %d %d %d\n", pk.a, pk.b, pk.c)
	z: Outer
	printf("zero: %d %lld %d %d\n", z.tag, z.inn.y, z.arr[2], z.last)
}
