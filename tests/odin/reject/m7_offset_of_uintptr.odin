// expect-error: type-mismatch
// M7: offset_of gives a 'uintptr' constant, which does not convert implicitly to 'int' (upstream; Vili accepted this before M7).
package main

S :: struct { a: u8, b: int }

main :: proc() {
	x: int = offset_of(S, b)
	_ = x
}
