// expect-error: invalid-op
// M5.5 (audit A-03): a polymorphic record whose body names a new instance of itself
// (Vili overflowed its stack).
package main
S :: struct($T: typeid) { next: ^S([1]T) }
main :: proc() { x: S(int); _ = x }
