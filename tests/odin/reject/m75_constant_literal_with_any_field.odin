// expect-error: invalid-op
// M7.5 (found by the tests/issues sweep): a value stored in an `any` field makes a compound
// literal non-constant upstream (`check_is_operand_compound_lit_constant`); Vili reported
// it as an unsupported feature.
package main

import "core:fmt"

Pair :: struct {
	name:  string,
	value: any,
}

PAIRS :: [2]Pair{{"a", 1}, {"b", "two"}}

main :: proc() {
	fmt.println(PAIRS)
}
