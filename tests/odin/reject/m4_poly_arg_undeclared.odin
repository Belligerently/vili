// expect-error: undeclared
// An argument of a direct call to a polymorphic procedure that does not check (found by
// difftest fuzz: inference stopped and the call panicked instead of reporting the error).
package main

sz :: proc($T: typeid) -> int {return size_of(T)}

main :: proc() {
	_ = sz([3]q16)
}
