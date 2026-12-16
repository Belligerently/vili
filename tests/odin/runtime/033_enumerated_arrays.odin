package main

// M5: enumerated arrays `[Enum]T` and `#sparse [Enum]T`: literals with enum indices and
// ranges, indexing (constant and variable, through pointers), assignment, `len`, and the
// subtraction of the smallest enum value in the enum's own type.

import "base:runtime"

Color :: enum { Red, Green, Blue }
Small :: enum u8 { A = 3, B, C, D }
Sparse :: enum { X = 1, Y = 5, Z = 9 }

names := [Color]string{ .Red = "red", .Green = "green", .Blue = "blue" }

p :: proc(i: int) { runtime.print_int(i); runtime.print_string(" ") }

bump :: proc(a: ^[Small]int, k: Small) { a[k] += 100 }

main :: proc() {
	for c in Color.Red..=Color.Blue {
		runtime.print_string(names[c]); runtime.print_string(" ")
	}
	runtime.print_string("\n")
	s := [Small]int{ .A = 1, .B ..= .D = 7 }
	k := Small.C
	s[k] += 5
	bump(&s, .D)
	p(s[.A]); p(s[.B]); p(s[.C]); p(s[.D]); p(len(s)); p(len([Small]int))
	runtime.print_string("\n")
	sp := #sparse[Sparse]int{ .X = 10, .Y = 50, .Z = 90 }
	z := Sparse.Z
	p(sp[.X]); p(sp[z]); p(len(sp)); p(size_of(sp))
	runtime.print_string("\n")
	ps := &s
	ps[.A] = 42
	p(s[.A])
	runtime.print_string("\n")
}
