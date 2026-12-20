// expect-error: not-assignable
// M7: an enum type's values cannot be iterated by reference.
package main

E :: enum { A, B }

main :: proc() {
	for &e in E { _ = e }
}
