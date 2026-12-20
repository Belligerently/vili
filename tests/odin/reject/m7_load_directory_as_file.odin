// expect-error: io
// M7: `#load` of a directory is an error (use `#load_directory`).
package main

main :: proc() {
	x := #load(".")
	_ = x
}
