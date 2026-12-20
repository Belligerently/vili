// expect-error: not-assignable
// M7: slicing a `[dynamic; N]T` value that is not addressable.
package main

main :: proc() {
	s := [dynamic; 2]int{1}[:]
	_ = s
}
