// expect-error: io
// M7: a file `#load` cannot find is an error at the directive.
package main

main :: proc() {
	x := #load("m7_no_such_file.bin")
	_ = x
}
