// expect-error: io
// M7: `#load_directory` of a missing path.
package main

main :: proc() {
	x := #load_directory("m7_no_such_directory")
	_ = x
}
