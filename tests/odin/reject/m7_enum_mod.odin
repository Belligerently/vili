// expect-error: invalid-op
// M7: % is not defined for enum values (upstream is_type_integer of the enum itself), unlike + - * /.
package main

E :: enum { A = 1, B = 7 }

main :: proc() {
	x := E.B
	y := x % E.A
	_ = y
}
