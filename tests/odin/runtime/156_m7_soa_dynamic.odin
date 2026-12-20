// M7 (ols core:encoding/cbor): '#soa[dynamic]T' and '#soa[]T': append_soa, len/cap, slicing (also of a fixed '#soa' array), a parameter of type '#soa[]P', make_soa/delete_soa/clear_soa, nil comparison.
package main

import "core:fmt"

P :: struct {
	x: f64,
	tag: u8,
	name: string,
}

total :: proc(s: #soa[]P) -> (t: f64) {
	for p in s {
		t += p.x
	}
	return
}

main :: proc() {
	d: #soa[dynamic]P
	fmt.println(d == nil, len(d), cap(d))
	for i in 0..<10 {
		append_soa(&d, P{f64(i) * 1.5, u8(i), "n"})
	}
	fmt.println(d == nil, len(d), cap(d) >= 10, d[3], d[9].x, d.tag[4])
	s := d[2:5]
	fmt.println(len(s), s[0], s.x[2], total(s), total(d[:]))
	s[1].name = "changed"
	fmt.println(d[3].name)
	m := make_soa(#soa[]P, 4)
	m[2] = {7, 7, "seven"}
	fmt.println(len(m), m[2], m == nil)
	delete_soa(m)
	f: #soa[6]P
	f[4].x = 2.25
	fs := f[3:]
	fmt.println(len(fs), fs[1].x, total(f[:]))
	clear_soa(&d)
	fmt.println(len(d))
	delete_soa(d)
	var: #soa[]P = nil
	fmt.println(var == nil, len(var))
}
