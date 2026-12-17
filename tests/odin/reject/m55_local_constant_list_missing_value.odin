// expect-error: syntax
// M5.5: a local list of constants needs one value per name.
package main
main :: proc() {
	X, Y :: 3
}
