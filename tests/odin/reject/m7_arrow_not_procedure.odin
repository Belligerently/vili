// expect-error: type-mismatch
// M7: 'x->f()' needs 'f' to be a procedure field.
package main

S :: struct { f: int }

main :: proc() {
	s: S
	s->f()
}
