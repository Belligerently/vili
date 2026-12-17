// expect-error: invalid-op
// M5.5 hardening (R-72): a field reached through a 'using' pointer field in a structure literal.
package main
T :: struct { name: string }
G :: struct { using t: ^T }
main :: proc() {
	g := G{name = "a"}
	_ = g
}
