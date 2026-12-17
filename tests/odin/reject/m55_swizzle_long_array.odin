// expect-error: undeclared
// M5.5: element letters name fields only of arrays of at most four elements.
package main

main :: proc() {
	v := [5]int{}
	_ = v.x
}
