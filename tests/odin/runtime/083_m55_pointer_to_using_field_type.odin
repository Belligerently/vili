package main

// M5.5: a pointer to a struct converts to the type of its `using`/`#subtype` field
// itself, `^Chan(T)` to `^Raw_Chan` (`core:testing`).
import "core:fmt"
Raw :: struct { a, b: int }
W :: struct($T: typeid) { #subtype impl: ^Raw }
U :: struct { using impl: ^Raw }
f :: proc(r: ^Raw) { fmt.println(r.a, r.b) }
main :: proc() {
	raw := Raw{1, 2}
	w := W(int){&raw}
	u := U{&raw}
	f(w)
	f(&w)
	f(u)
	f(&u)
	pw := &w
	f(pw)
	more()
}
V :: struct { x: int, using r: Raw }
g :: proc(r: Raw) { fmt.println("g", r.a, r.b) }
more :: proc() {
	v := V{7, {8, 9}}
	g(v)
	g(&v)
	f(&v)
}
