// expect-error: type-mismatch
// M7: `#location` of a type is an error.
package main

main :: proc() {
	T :: struct { a: int }
	x := #location(T)
	_ = x
}
