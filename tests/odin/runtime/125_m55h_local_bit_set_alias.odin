// M5.5 hardening (R-72): a local constant naming a 'bit_set' type is an alias, usable
// afterwards (it was refused as a cyclic reference; upstream test 7598).
package main
import "core:fmt"

main :: proc() {
	C :: bit_set[1..=9]
	L :: bit_set[0..<4]
	M :: bit_set[1..=9; u16]
	D :: distinct bit_set[0..<8]
	std :: size_of(C)
	c: C = {1, 9}
	m: M = {2}
	d: D = {7}
	fmt.println(std, size_of(L), size_of(M), size_of(D), c, m, d, 9 in c, card(c))
}
