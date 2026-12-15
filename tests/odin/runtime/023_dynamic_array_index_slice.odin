// Indexing and slicing dynamic arrays (directly and through a pointer, like slices), then an
// out-of-bounds index reported by the runtime's bounds check (stderr and exit status).
package main

import "base:runtime"

bump :: proc(p: ^[dynamic]int, s: ^[]int) {
	p[0] += 100
	s[1] = -1
	t := p[1:3]
	t[0] += 1000
}

main :: proc() {
	d: [dynamic]int
	for i in 0 ..< 6 {
		append(&d, i * i)
	}
	d[2] = 42
	s := d[1:4]
	bump(&d, &s)
	for v in d {
		runtime.print_int(v)
		runtime.print_string(" ")
	}
	runtime.print_string("\n")
	all := d[:]
	runtime.print_int(len(all) + len(d[3:]) * 10 + len(s) * 100)
	runtime.print_string("\n")
	k := len(d)
	runtime.print_int(d[k])
	runtime.print_string("\n")
}
