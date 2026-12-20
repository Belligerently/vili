// expect-unsupported
// M7.5 (found by the tests/issues sweep, test_issue_7700): a field of a constant `#soa`
// array is upstream the constant array of that field of each element. Vili does not fold it;
// where a constant is required it reported "Expected a constant value", blaming the program.
package main

import "core:fmt"

Field :: struct { name: string, n: int }
STUFF :: #soa[3]Field{{"i", 1}, {"f", 2}, {"p", 3}}
N :: STUFF.n[2]

main :: proc() {
	fmt.println(N)
}
