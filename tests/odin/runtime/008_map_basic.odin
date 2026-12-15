package main

import "base:runtime"

main :: proc() {
	m := make(map[int]int)
	for i in 0..<20 {
		m[i * 7] = i * i
	}
	runtime.print_int(len(m)); runtime.print_string("\n")
	runtime.print_int(m[49]); runtime.print_string(" "); runtime.print_int(m[50]); runtime.print_string("\n")
	v, ok := m[14]
	runtime.print_int(v); runtime.print_string(" "); runtime.print_int(int(ok)); runtime.print_string("\n")
	if 21 in m { runtime.print_string("has 21\n") }
	if 22 not_in m { runtime.print_string("no 22\n") }
	delete_key(&m, 21)
	m[0] += 100
	total := 0
	for k, val in m { total += k * 3 + val }
	runtime.print_int(total); runtime.print_string(" "); runtime.print_int(len(m)); runtime.print_string("\n")

	names := make(map[string]int)
	names["one"] = 1; names["two"] = 2; names["three"] = 3
	names["four"] = 4
	klen, vsum := 0, 0
	for k, val in names {
		klen += len(k); vsum += val
	}
	runtime.print_int(klen); runtime.print_string(" "); runtime.print_int(vsum); runtime.print_string(" "); runtime.print_int(names["three"]); runtime.print_string("\n")
	delete(names)
	delete(m)
}
