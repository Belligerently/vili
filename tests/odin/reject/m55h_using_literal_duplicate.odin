// expect-error: redeclared
// M5.5 hardening (R-72): a field reached through 'using' set twice in a structure literal.
package main
T :: struct { name: string }
G :: struct { using t: T }
main :: proc() {
	g := G{name = "a", name = "b"}
	_ = g
}
