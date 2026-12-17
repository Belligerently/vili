// expect-error: invalid-op
// M5.5: a value switch on a union rejects the same variant value twice.
package main

A :: enum { X, Y }
B :: enum { P = 1 }
U :: union { A, B }

main :: proc() {
	u: U
	switch u {
	case A.Y, B.P:
	case .Y:
	}
}
