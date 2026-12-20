// expect-error: invalid-op
// M7.5: constant struct literals do not compare as constants (upstream is_type_constant_type).
package main
S :: struct { a: int }
X :: S{1}
#assert(X == S{1})
main :: proc() {}
