// expect-error: const-overflow
// M5.5: an inferred result type is the default type of its constant.
package main
BIG :: 1 << 64
result :: proc() -> (n := BIG) { return }
main :: proc() { _ = result() }
