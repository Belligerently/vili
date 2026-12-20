// M7 (ols core:reflect struct_fields_zipped): soa_zip with positional and named fields and with a hint type, soa_unzip, and iteration over the zipped result.
package main

import "core:fmt"
import "core:reflect"

Pair :: struct {
	a: int,
	b: f32,
}

Foo :: struct {
	x: int `json:"ex"`,
	name: string,
	ok: bool,
}

main :: proc() {
	xs := []int{1, 2, 3, 4}
	ys := []f32{0.5, 1.5, 2.5}
	z := soa_zip(xs, ys)
	fmt.println(len(z), z[1], z[2]._0, z._1[0])
	p: #soa[]Pair = soa_zip(a = xs, b = ys)
	fmt.println(len(p), p[2], p.b[1])
	q: #soa[]Pair = soa_zip(xs, ys)
	fmt.println(q[0])
	us, vs := soa_unzip(p)
	fmt.println(us, vs)
	for f, i in reflect.struct_fields_zipped(Foo) {
		fmt.println(i, f.name, f.type, f.tag, f.offset, f.flags)
	}
	fields := reflect.struct_fields_zipped(Foo)
	fmt.println(len(fields), fields[1].name)
}
