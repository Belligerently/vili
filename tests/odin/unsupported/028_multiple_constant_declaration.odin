// expect-unsupported
// Declares two constants in one declaration (`A, B :: 1, 2`), which the official compiler
// accepts. Not supported by Vili yet (M5); replaces 016, enumerated arrays, now supported.
package main

A, B :: 1, 2

main :: proc() {
	_ = A + B
}
