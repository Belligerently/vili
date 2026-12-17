package main

// M5.5: `d == nil` on dynamic arrays and maps compares the data pointer (an internal
// error before M5.5).
import "core:fmt"
A :: [dynamic]int
main :: proc() {
	d: A
	p := &d
	s: []int
	m: map[int]int
	fmt.println(d == nil, p^ == nil, s == nil, m == nil, nil == p^)
	append(p, 1)
	fmt.println(d == nil, p^ != nil, d != nil)
}
