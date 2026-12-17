// expect-error: undeclared
// M5.5: a polymorphic record parameter is selected through the type only, not a value.
package main

Chan :: struct($T: typeid, $D: int = 0) { x: T }

main :: proc() {
	c: Chan(int)
	_ = c.D
}
