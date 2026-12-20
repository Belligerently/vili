// expect-unsupported
// M7: an enum with a big-endian base is byte-swapped in memory; Vili refuses atomics on it.
package main

import "base:intrinsics"

E :: enum u32be { A, B }

main :: proc() {
	x := E.A
	intrinsics.atomic_store(&x, E.B)
}
