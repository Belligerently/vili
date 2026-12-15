package main

import "base:runtime"

Point :: struct { x, y: int }

counter: int

@(init)
setup :: proc "contextless" () { counter = 41 }

bump :: proc() { counter += context.user_index }

apply :: proc(f: proc(), n: int) { for _ in 0..<n { f() } }

main :: proc() {
	p := new(Point)
	p.x, p.y = 3, 4
	runtime.print_int(p.x * p.y); runtime.print_string("\n")
	free(p)

	s := make([]int, 5)
	for i in 0..<len(s) { s[i] = i * i }
	runtime.print_int(s[4]); runtime.print_string("\n")
	delete(s)

	d: [dynamic]int
	for i in 0..<10 { append(&d, i) }
	total := 0
	for v in d { total += v }
	runtime.print_int(total); runtime.print_string(" ")
	runtime.print_int(len(d)); runtime.print_string("\n")
	delete(d)

	{
		context.user_index = 2
		apply(bump, 3)
	}
	apply(bump, 1)
	runtime.print_int(counter); runtime.print_string("\n")
	assert(counter == 47, "counter")
}
