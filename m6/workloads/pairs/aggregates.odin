// M6 paired kernel: aggregate-heavy code: small structs passed and returned by value
// (24-byte vectors, a 72-byte matrix), copied and composed in a loop.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

Vec3 :: struct { x, y, z: f64 }
Mat3 :: struct { r0, r1, r2: Vec3 }

add :: proc(a, b: Vec3) -> Vec3 { return Vec3{a.x + b.x, a.y + b.y, a.z + b.z} }
scale :: proc(a: Vec3, s: f64) -> Vec3 { return Vec3{a.x * s, a.y * s, a.z * s} }
dot :: proc(a, b: Vec3) -> f64 { return a.x * b.x + a.y * b.y + a.z * b.z }
mul :: proc(m: Mat3, v: Vec3) -> Vec3 { return Vec3{dot(m.r0, v), dot(m.r1, v), dot(m.r2, v)} }
rot :: proc(m: Mat3) -> Mat3 { return Mat3{m.r1, m.r2, scale(m.r0, 0.999)} }

N :: 2_000_000

main :: proc() {
	s := f64(seed_v)
	m := Mat3{Vec3{0.3, 0.1, 0.0}, Vec3{-0.1, 0.3, 0.1}, Vec3{0.0, -0.1, 0.3}}
	v := Vec3{s, 2 * s, 0.5}
	acc := Vec3{}
	for i in 0 ..< N {
		w := mul(m, v)
		v = add(add(w, scale(v, 0.3)), Vec3{1, 0.5, 0.25})
		acc = add(acc, v)
		if i % 1024 == 0 { m = rot(m) }
	}
	printf("%.6f %.6f %.6f\n", acc.x, acc.y, acc.z)
}
