// expect-error: type-mismatch
// M5.5 hardening: behind a pointer a distinct copy does not satisfy the specialization
// (official: '^Bar' is not a '^Foo').
package main

Foo :: struct { a: int }
Bar :: distinct Foo

takep :: proc(x: $T/^Foo) -> int { return x.a }

main :: proc() {
	bar := Bar{1}
	_ = takep(&bar)
}
