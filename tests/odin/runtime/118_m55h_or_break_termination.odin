// M5.5 hardening (R-73): procedures that end in an infinite loop and need no return, even
// with `or_break`s that leave only an inner loop or a procedure literal's loop, or with
// `or_continue`. They are compiled and referenced; `count` runs.
package main

import "core:fmt"

n := 0
f :: proc() -> (int, bool) { n += 1; return n, n < 3 }

inner :: proc() -> int {
	for {
		for { x := f() or_break; _ = x }
		if n > 100 { fmt.println("unreachable") }
	}
}
literal :: proc() -> int {
	for {
		g := proc() { for { _ = f() or_break } }
		g()
	}
}
cont :: proc() -> int {
	for {
		_ = f() or_continue
	}
}

count :: proc() -> int {
	total := 0
	for {
		x := f() or_break
		total += x
	}
	return total
}

main :: proc() {
	procs := [?]proc() -> int{inner, literal, cont}
	fmt.println(len(procs), count())
}
