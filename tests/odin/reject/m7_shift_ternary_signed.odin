// expect-error: shift-signed
// M7: a non-constant untyped shift amount takes the shifted operand's type, so a signed
// operand is refused (as upstream); an unsigned one is fine (runtime/175).
package main

main :: proc() {
	n := 37
	c := n > 3
	x := n >> (1 if c else 2)
	_ = x
}
