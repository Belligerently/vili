// expect-error: type-mismatch
// M7.5: a constant parameter must have a constant type (upstream check_constant_parameter_value),
// reported even when nothing calls the procedure.
package main

P :: struct { n: int }

field :: proc($p: P) -> int {
	return 1
}

main :: proc() {
}
