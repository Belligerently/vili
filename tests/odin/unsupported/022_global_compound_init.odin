// expect-unsupported
// A global initialized with a compound literal. Vili supports only constant scalar
// (or nil/zero) global initializers so far (M3B limitation).
package main

table := [3]int{1, 2, 3}

main :: proc() {
	_ = table[0]
}
