// M7.5: `#soa[dynamic; N]T` (columns inline as in #soa[N]T, then a length), previously
// refused as unsupported; `#unroll(N)` over a slice; intrinsics.soa_copy_from_slice.
package main

import "base:intrinsics"
import "core:fmt"

V :: struct {
	x: f32,
	y: u8,
}

total :: proc(a: ^#soa[dynamic; $N]$T) -> (int, f32) {
	sum: f32
	for v in a {
		sum += v.x
	}
	return N, sum
}

main :: proc() {
	a: #soa[dynamic; 4]V
	fmt.println(len(a), cap(a), size_of(a), a)
	fmt.println(append(&a, V{1, 1}), append(&a, V{2, 2}, V{3, 3}, V{4, 4}, V{5, 5}), append(&a, V{6, 6}))
	fmt.println(a, pop(&a), pop_front(&a), len(a))
	fmt.println(inject_at(&a, 0, V{7, 7}), inject_at(&a, 0, V{8, 8}, V{9, 9}), a)
	ordered_remove(&a, 0)
	unordered_remove(&a, 0)
	fmt.println(a[:], len(a))
	resize(&a, 3)
	fmt.println(a, a.x, a.y)
	s := a[1:3]
	s.x[0] = 2.5
	a.y[2] = 9
	fmt.println(a.x[1], s, typeid_of(type_of(a.x)), typeid_of(type_of(a)))
	for &v, i in a {
		v.x += f32(i)
	}
	n := 0
	#unroll(2) for v in a.x {
		n += int(v)
	}
	fmt.println(a, n)
	clear(&a)
	x := f32(3)
	b := #soa[dynamic; 4]V{{1, 2}, {x, 4}}
	c := #soa[dynamic; 4]V{2 = {5, 6}}
	fmt.println(b, c, len(c), total(&b))
	fmt.printf("%v %T\n", b, b)
	p := &b[1]
	p.y = 40
	fmt.println(b[1], b.y)

	d: #soa[dynamic]V
	defer delete(d)
	resize(&d, 3)
	vs := []V{{10, 1}, {11, 2}}
	intrinsics.soa_copy_from_slice(&d, 1, vs)
	fmt.println(d[:])
}
