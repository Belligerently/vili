package main

// M5.5: `for x in f()` over a dynamic array value that is not addressable iterates a
// copy of its header (stdlib survey).
import "core:fmt"
A :: [dynamic]int
sum :: proc(a: A) -> (s: int) {
	for x in a { s += x }
	for x, i in a { s += x * i }
	return
}
mk :: proc() -> A { d: A; append(&d, 4, 5, 6); return d }
f :: proc() -> int {
	return 7
	g :: proc() {}
}
main :: proc() {
	d: A
	append(&d, 1, 2, 3)
	t := 0
	for x in mk() { t += x }
	fmt.println(sum(d), t, f())
}
