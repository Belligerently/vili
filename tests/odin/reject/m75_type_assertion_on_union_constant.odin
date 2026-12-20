// expect-error: invalid-op
// M7.5 final audit: a union constant declared as a conversion is still a constant, so a
// type assertion on it is refused, as upstream.
package main

U :: union {
	int,
	f32,
}
UV :: U(7)

main :: proc() {
	x := UV.(int)
	_ = x
}
