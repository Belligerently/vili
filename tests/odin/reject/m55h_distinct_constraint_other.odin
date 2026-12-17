// expect-error: type-mismatch
// M5.5 hardening: a different record with the same fields does not satisfy $T/Foo.
package main

Foo :: struct { a: int }
Other :: struct { a: int }

take :: proc(x: $T/Foo) -> int { return x.a }

main :: proc() {
	_ = take(Other{1})
}
