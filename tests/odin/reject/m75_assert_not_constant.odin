// expect-error: invalid-op
// M7.5: '#assert' of a non-constant is reported at the directive, as upstream.
package main
x := 3
main :: proc() {
	#assert(x == 3)
}
