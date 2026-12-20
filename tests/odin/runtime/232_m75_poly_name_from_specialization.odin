// M7.5 (found by the stdlib survey re-run): a polymorphic name declared inside a parameter's
// specialization (`$T/[]$E`) is visible to a later constant parameter's type
// (`$pred: proc(x: E) -> bool`). A change earlier in M7.5 made Vili report
// "Undeclared name: E" at the declaration (core:slice `sort_by_constant`). Vili does not
// implement calls with a procedure as a constant parameter yet, so the declarations are
// checked (every declaration of the main package is) but not called.
package main

import "core:fmt"

first_matching :: proc(data: $T/[]$E, $pred: proc(x: E) -> bool) -> (E, bool) {
	for x in data {
		if pred(x) {
			return x, true
		}
	}
	return {}, false
}

count_kept :: proc(m: $M/map[$K]$V, $keep: proc(k: K, v: V) -> bool) -> int {
	n := 0
	for k, v in m {
		if keep(k, v) {
			n += 1
		}
	}
	return n
}

scaled :: proc(data: $T/[]$E, $N: E) -> E {
	s: E
	for x in data {
		s += x * N
	}
	return s
}

main :: proc() {
	xs := []int{5, 3, 9, 1, 7}
	fmt.println(scaled(xs, 3))
	fs := []f32{0.5, 1.5}
	fmt.println(scaled(fs, 2))
}
