// expect-error: syntax
// M5.5: types without names, then a named field (upstream reads the first group as names).
package main
Q :: struct {
	^int,
	name: string,
}
main :: proc() {}
