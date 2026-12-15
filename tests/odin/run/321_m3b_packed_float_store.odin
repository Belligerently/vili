// M3B regression (found by `difftest layout`, seed 1000009): a float constant stored into a
// packed struct at an unaligned stack offset beyond the immediate ranges. The native
// backend built the constant in the register that held the address.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

P :: struct #packed { a: i32, x: f64, b: i8, y: f64, z: f32 }

main :: proc() {
	pad: [40]i64
	for i in 0 ..< 40 { pad[i] = i64(i) }
	p := P{7, 22.75, 3, -1234.0625, 0.1}
	q := P{8, 12345.125, 4, 3.3, 2.7}
	printf("%d %d %.4f %.4f %.4f\n", p.a, q.a, p.x, p.y, f64(p.z))
	printf("%.4f %.4f %.4f %lld\n", q.x, q.y, f64(q.z), pad[39])
}
