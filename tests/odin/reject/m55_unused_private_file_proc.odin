// expect-error: type-mismatch
// M5.5: an unused `@(private="file")` procedure of the main package is checked (upstream checks
// every declaration of the package; Vili skipped file-private ones).
package main

@(private="file")
unused :: proc() {
	x: int = "s"
}

main :: proc() {}
