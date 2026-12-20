// M7.5: #soa pointers (`#soa^T`, `&s[i]`) and `for &v in` over #soa arrays (upstream
// Type_SoaPointer). Previously refused as unsupported.
package main

import "core:fmt"

V :: struct { x: int, y: f32 }

bump :: proc(p: ^#soa[]V) {
	for &v in p {
		v.x += 1
	}
}

main :: proc() {
	a := #soa[3]V{{1, 1}, {2, 2}, {3, 3}}
	for &v, i in a {
		v.x *= 10
		v.y += f32(i)
	}
	fmt.println(a)
	d := make(#soa[dynamic]V)
	defer delete(d)
	append(&d, V{5, 5}, V{6, 6})
	for &v in d {
		v.y = -v.y
	}
	fmt.println(d[:])
	s := a[:]
	for &v in s {
		v.x += 1
	}
	fmt.println(a)
	p := &a
	fmt.println(p[1], p.x[2], len(p))
	p[0].y = 9
	p.x[1] = 77
	fmt.println(a)
	q: #soa^#soa[3]V = &a[1]
	fmt.println(q.x, q^)
	q.y = 100
	fmt.println(a)
	sp := &s
	bump(sp)
	fmt.println(a)
	for v, i in p {
		fmt.print(v.x, i, "")
	}
	fmt.println()
	for &v in p {
		v.x = 0
	}
	fmt.println(a)
	extra()
}

set_y :: proc(p: #soa^#soa[3]V, y: f32) {
	p.y = y
}

extra :: proc() {
	a := #soa[3]V{{1, 1}, {2, 2}, {3, 3}}
	p0, p1 := &a[0], &a[1]
	p1b := &a[1]
	fmt.println(size_of(p0), align_of(p0), p0 == p1, p1 == p1b, p0 != p1)
	fmt.println(typeid_of(type_of(p0)))
	set_y(&a[2], 42)
	p1^ = V{8, 8}
	fmt.println(a)
	s := a[1:]
	for &v, i in s {
		v.x += i * 100
	}
	fmt.println(a)
	d := make(#soa[dynamic]V)
	defer delete(d)
	append(&d, V{1, 1}, V{2, 2}, V{3, 3})
	r := &d[2]
	r.x, r.y = 30, 31
	for &v in d {
		w := v
		w.x += 1
	}
	fmt.println(d[:])
	n: #soa^#soa[3]V
	fmt.println(n == nil, p0 == nil)
	// The loop variable aliases the element: whole assignment, `&v`, copies.
	b := #soa[3]V{{1, 1}, {2, 2}, {3, 3}}
	for &v, i in b {
		if i == 0 {
			v = V{9, 9}
		}
		q := &v
		q.y += 0.5
		c := v
		c.x = -1
		fmt.print(c.x, v.x, "")
	}
	fmt.println()
	fmt.println(b)
}
