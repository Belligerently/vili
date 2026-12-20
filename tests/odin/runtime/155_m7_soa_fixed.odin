// M7 (ols core:encoding/cbor unmarshal.odin): fixed '#soa[N]T' arrays: element and field access, columns, 'for' (also '#reverse'), access through a pointer, typeid and value printing.
package main

import "core:fmt"

Vec :: struct {
	x, y: f32,
	name: string,
	id: u8,
}

V3 :: [3]i32

main :: proc() {
	a: #soa[4]Vec
	a[0] = {1, 2, "a", 7}
	a[1].x = 5
	a[1].name = "bee"
	a[2] = a[0]
	a[2].id += 3
	fmt.println(a[0], a[1].x, a[1], len(a), size_of(a), align_of(a))
	fmt.println(a.x, a.name, a[2].id)
	for v, i in a {
		fmt.println(i, v.name, v.x + v.y)
	}
	#reverse for v in a {
		fmt.print(v.id, " ")
	}
	fmt.println()
	b: #soa[3]V3
	b[1] = {1, 2, 3}
	b[2].y = 9
	b[0].z = -4
	fmt.println(b[1], b[2], b[0], b.y, b.x[1])
	p := &a
	p[3].name = "via ptr"
	fmt.println(p[3].name, len(p), a[3])
	fmt.println(typeid_of(type_of(a)), typeid_of(type_of(b)))
	j := 1
	a[j + 1].y = 100
	fmt.println(a[2].y)
	fmt.println(a)
}
