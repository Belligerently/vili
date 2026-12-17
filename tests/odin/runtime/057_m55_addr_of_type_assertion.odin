package main

// M5.5: `&u.(T)` on an addressable union points into the union; a failed check reports
// the official message and traps (upstream `type_assertion_check`).
import "core:fmt"
P :: struct { x, y: int }
U :: union { int, P, [4]u8 }
One :: union { P }
H :: struct { tag: int, u: U }
mk :: proc() -> U { return P{7, 8} }
bump :: proc(p: ^P) { p.x += 100; p.y *= 2 }
main :: proc() {
	u: U = P{1, 2}
	bump(&u.(P))
	fmt.println(u)
	h := H{1, 42}
	ip := &h.u.(int)
	ip^ += 1
	fmt.println(h)
	hp := &h
	(&hp.u.(int))^ = 9
	fmt.println(h.u)
	q := mk().(P)
	fmt.println(q)
	o: One = P{3, 4}
	bump(&o.?)
	fmt.println(o)
	a, b := &u.(P), &h.u.(int)
	fmt.println(a^, b^)
	v := 5
	x: any = v
	xp := &x.(int)
	fmt.println(xp^)
	arr: U = [4]u8{1, 2, 3, 4}
	(&arr.([4]u8))[2] = 99
	fmt.println(arr)
	bad := &u.(int)
	fmt.println(bad^)
}
