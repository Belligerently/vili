package main

// M5 (found classifying karl2d and odin-http):
// - `for init; x in y` and `for init; k, v in m`: a range loop with an initial statement
//   (core:encoding/json, karl2d);
// - a polymorphic struct's `where` clause on the line after its header
//   (core:container/handle_map);
// - a file-scope `when` whose condition names a constant declared by an `else when` branch
//   of an earlier `when` chain (karl2d's backend choosers).

import "core:fmt"

Iter :: struct { i, n: int }
make_iter :: proc(n: int) -> Iter { return Iter{n = n} }
next :: proc(it: ^Iter) -> (v: int, idx: int, ok: bool) {
	if it.i >= it.n { return }
	it.i += 1
	return it.i * 10, it.i - 1, true
}

Pair :: struct($T: typeid, $U: typeid)
	where
		size_of(T) <= 8,
		size_of(U) <= 8
{
	a: T,
	b: U,
}

when ODIN_OS == .Windows {
	BACKEND_DEFAULT :: "windows"
} else when ODIN_OS == .Linux {
	BACKEND_DEFAULT :: "linux"
} else when ODIN_OS == .Darwin {
	BACKEND_DEFAULT :: "darwin"
} else {
	BACKEND_DEFAULT :: "other"
}

when CONFIG_BACKEND == "" {
	BACKEND :: BACKEND_DEFAULT
} else {
	BACKEND :: CONFIG_BACKEND
}

when BACKEND == "darwin" {
	BACKEND_ID :: 3
} else {
	BACKEND_ID :: 0
}

CONFIG_BACKEND :: #config(VILI_TEST_BACKEND, "")

main :: proc() {
	for it := make_iter(3); v, i in next(&it) {
		fmt.println(v, i, it.i)
	}
	m: map[string]int
	defer delete(m)
	m["a"] = 1
	for first := true; k, val in m {
		fmt.println(first, k, val)
		first = false
	}
	sl := []int{4, 5}
	outer: for s := sl; x in s {
		for y in 0..<3 {
			if y == 1 { continue outer }
			fmt.println(x, y)
		}
	}
	it := 99
	fmt.println(it)

	p := Pair(i32, f64){a = 1, b = 2.5}
	fmt.println(p, typeid_of(type_of(p)))

	fmt.println(BACKEND, BACKEND_ID)
}
