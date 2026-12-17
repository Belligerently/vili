// expect-error: invalid-op
// M5.5 (audit A-04): a polymorphic procedure instantiating itself with a new type each time
// is stopped at upstream's limit of 100 levels (Vili ran out of memory).
package main
f :: proc(x: $T) { f([1]T{x}) }
main :: proc() { f(1) }
