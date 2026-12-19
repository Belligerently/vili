// M6.5: `#no_bounds_check` and `#bounds_check` (procedure tag and statement directive).
// Unchecked accesses here stay inside the backing array, so their values are defined; the
// last access is out of range under `#bounds_check` and must report as upstream does.
package main

import "core:fmt"

b := [6]int{10, 11, 12, 13, 14, 15}

// The tag: no check for an index past the slice's length (still inside `b`).
past :: proc(s: []int, i: int) -> int #no_bounds_check { return s[i] }

// `#bounds_check` inside an unchecked procedure turns checks back on.
checked_again :: proc(s: []int, i: int) -> int #no_bounds_check {
	x := s[i + 1]
	#bounds_check { x += s[i] }
	return x
}

// A nested procedure literal starts afresh: its accesses are checked.
outer :: proc(s: []int) -> int #no_bounds_check {
	inner := proc(s: []int, i: int) -> int { return s[i] }
	return s[3] + inner(s, 1)
}

main :: proc() {
	s := b[:2]
	i := 3
	fmt.println(past(s, i), past(s, 5))
	#no_bounds_check { fmt.println(s[i], s[i + 1]) }
	#no_bounds_check if s[4] == 14 { fmt.println("if", s[i]) }
	n := 0
	#no_bounds_check for k in 0 ..< 6 { n += s[k] }
	fmt.println("for", n)
	#no_bounds_check x := s[5]
	#no_bounds_check x += s[4]
	fmt.println("decl", x)
	// Slicing past the length (within the backing array) is not checked either.
	hi := 5
	#no_bounds_check {
		t := s[1:hi]
		fmt.println("slice", t, len(t))
	}
	fmt.println(checked_again(s, 0), outer(s))
	{
		#no_bounds_check defer fmt.println("deferred", len(s))
	}
	fmt.println(checked_again(s, 2))
}
