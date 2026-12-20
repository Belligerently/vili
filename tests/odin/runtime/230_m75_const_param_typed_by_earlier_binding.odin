// M7.5 (found by the tests/issues sweep, test_issue_poly_proc_dollar_param): the type of a
// `$` parameter may name a type an earlier parameter binds (`Box($T)`, `^$T`, `[]$T`). Vili
// resolved it when declaring the template and reported "Undeclared name: T".
package main

import "core:fmt"

Box :: struct($T: typeid) { value: T }

add_to_box :: proc(box: Box($T), $N: T) -> T {
	return box.value + N
}

fill :: proc(xs: []$T, $V: T) {
	for &x in xs {
		x = V
	}
}

scaled :: proc(p: ^$T, $K: T, $M: [2]T) -> [2]T {
	return {p^ * K * M[0], p^ * K * M[1]}
}

main :: proc() {
	fmt.println(add_to_box(Box(i32){41}, 1))
	fmt.println(add_to_box(Box(f64){1.5}, 2))
	xs := []u8{1, 2, 3}
	fill(xs, 9)
	fmt.println(xs)
	v := 3
	fmt.println(scaled(&v, 2, [2]int{10, 100}))
}
