// expect-error: invalid-op
package main

E :: enum { A, B, C }

main :: proc() {
	e := E.A
	switch e {
	case .A:
	case .C:
	}
}
