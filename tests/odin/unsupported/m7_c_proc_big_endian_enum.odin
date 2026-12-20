// expect-unsupported
// M7: upstream passes an enum with a big-endian base to a "c" procedure in its byte order;
// Vili keeps such values native outside memory and refuses them in "c" signatures.
package main

E :: enum u16be { A, B }

f :: proc "c" (e: E) -> int { return int(e) }

main :: proc() {
	_ = f(.B)
}
