// M5.5 (found by --check-all): a typed ternary branch is the hint of the other
// (core:mem), and `&{...}` takes a pointer hint's element type (core:os).
package main

import "core:fmt"

Mode :: enum { Alloc, Alloc_Non_Zeroed, Free }
Span :: struct { sec, nsec: i64 }

total :: proc(s: ^Span) -> i64 { return s.sec * 1000 + s.nsec }

main :: proc() {
	resize := true
	m := Mode.Alloc if !resize else .Alloc_Non_Zeroed
	fmt.println(m, total(&{sec = 2, nsec = 5}))
}
