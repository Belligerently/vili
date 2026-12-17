// M5.5 hardening (regression found by the real-world re-run): a distinct copy of a record,
// at any depth, satisfies a $T/Record specialization by value, as upstream.
package main

import "core:fmt"

Foo :: struct { a: int }
Bar :: distinct Foo
Baz :: distinct Bar
Alias :: Foo

take :: proc(x: $T/Foo) -> int { return x.a }
takep :: proc(x: $T/^Foo) -> int { return x.a }

main :: proc() {
	alias := Alias{4}
	fmt.println(take(Foo{1}), take(Bar{2}), take(Baz{3}), take(alias), takep(&alias))
}
