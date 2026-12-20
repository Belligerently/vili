// expect-error: arg-count
// M7: `#load_hash` takes two arguments.
package main

main :: proc() {
	x := #load_hash("m7_load_hash_arity.odin")
	_ = x
}
