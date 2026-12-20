// expect-error: invalid-op
// M7: a value covered by an enum case range cannot appear in another case.
package main

E :: enum { A, B, C, D }

main :: proc() {
	e := E.A
	switch e {
	case .A ..= .C:
	case .B, .D:
	}
}
