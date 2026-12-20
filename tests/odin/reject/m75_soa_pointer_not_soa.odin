// expect-error: invalid-op
// M7.5: `#soa ^T` needs an #soa array type.
package main

main :: proc() {
	p: #soa^[]int
	_ = p
}
