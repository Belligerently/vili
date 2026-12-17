// expect-error: invalid-op
// M5.5 (audit A-04): the same with a new constant each time (Vili never finished).
package main
f :: proc($N: int) -> int { return f(N + 1) }
main :: proc() { _ = f(1) }
