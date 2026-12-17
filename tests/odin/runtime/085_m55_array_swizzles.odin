package main

// M5.5: array element letters `.x`..`.w`/`.r`..`.a` and swizzles `.zyx` as values and
// assignment targets, `v.xy = v.yx` included (`core:math/noise`, `core:image`).
import "core:fmt"
V3 :: [3]f64
V2 :: [2]f64
dot :: proc(a, b: V2) -> f64 { return a.x*b.x + a.y*b.y }
main :: proc() {
	v := V3{1, 2, 3}
	v.x += 10
	v.b = 7
	p := &v
	p.y = 5
	fmt.println(v, v.x, v.g, p.z)
	fmt.println(v.xy, v.zyx, v.bgr, v.xx, p.zy)
	w: V2 = v.yz
	fmt.println(w, dot(v.xz, w))
	q := [4]i32{1, 2, 3, 4}
	r := q.wzyx
	fmt.println(r, q.xyzw, len(q.xy), type_of(q.xyzw) == [4]i32)
	c := [4]u8{10, 20, 30, 40}
	fmt.println(c.rgba, c.a, c.bgr)
	more()
}

RGB :: [3]u8
RGBA :: [4]u8
set :: proc(o: ^RGBA, p: RGB) { o.rgb = p }
more :: proc() {
	v := [3]int{1, 2, 3}
	v.xy = v.yx
	fmt.println(v)
	v.zyx = [3]int{7, 8, 9}
	fmt.println(v)
	px := RGBA{0, 0, 0, 255}
	set(&px, {1, 2, 3})
	m: [4][4]f32
	m[3].xyz = [3]f32{4, 5, 6}
	arr := []RGBA{{}, {}}
	arr[1].bgr = RGB{9, 8, 7}
	fmt.println(px, m[3], arr)
}
