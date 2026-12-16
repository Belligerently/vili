package main

// M5: procedure values cast to and from `rawptr` and between procedure types (upstream
// `check_cast_internal`; `append` of a procedure value uses `rawptr(arg)`), and procedure
// groups whose candidates take a procedure parameter naming a polymorphic type
// (core:slice `sort_by`), called with procedure literals and named procedures.

import "core:fmt"
import "core:slice"

Handler :: #type proc(event: string, data: rawptr)
Op :: proc(a, b: int) -> int

add :: proc(x, y: int) -> int { return x + y }
by_len :: proc(a, b: string) -> bool { return len(a) < len(b) }

apply :: proc{ apply_one, apply_two }
apply_one :: proc(xs: []$E, f: proc(x: E) -> E) { for &x in xs { x = f(x) } }
apply_two :: proc(xs: []$E, f: proc(x, y: E) -> E, init: E) -> E {
	acc := init
	for x in xs { acc = f(acc, x) }
	return acc
}

main :: proc() {
	hs: [dynamic]Handler
	defer delete(hs)
	append(&hs, proc(e: string, d: rawptr) { fmt.println("event", e, (^int)(d)^) })
	n := 7
	for h in hs { h("go", &n) }
	p := rawptr(add)
	q := Op(p)
	fmt.println(q(2, 3), p != nil, rawptr(q) == p)
	r := (proc(a, b: int) -> int)(add)
	fmt.println(r(10, 20))
	names := []string{"carol", "al", "bob", "dave"}
	slice.sort_by(names, by_len)
	fmt.println(names)
	slice.sort_by(names, proc(a, b: string) -> bool { return a > b })
	fmt.println(names)
	xs := []int{1, 2, 3}
	apply(xs, proc(x: int) -> int { return x * x })
	fmt.println(xs, apply(xs, add, 100))
}
