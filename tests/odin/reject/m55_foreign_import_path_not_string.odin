// expect-error: type-mismatch
// M5.5: a foreign import path must be a constant string.
package main
N :: 3
foreign import lib { N }
main :: proc() {}
