// expect-error: syntax
// M7: an unknown collection in a `#load` path.
package main

main :: proc() {
	x := #load("no_such_collection:file.bin")
	_ = x
}
