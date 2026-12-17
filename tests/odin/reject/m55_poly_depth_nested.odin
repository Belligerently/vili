// expect-error: invalid-op
// M5.5: the same for a polymorphic procedure declared in a body, which may call itself.
package main
main :: proc() {
	g :: proc(x: $T) { g([1]T{x}) }
	g(1)
}
