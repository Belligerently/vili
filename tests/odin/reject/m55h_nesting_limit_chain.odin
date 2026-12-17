// expect-error: syntax
// M5.5 hardening (R-73): code nested more than 100 levels deep is a syntax error, as in
// the official compiler, which measures the depth of the syntax tree: each operator of a
// chain adds a level (upstream tests/issues nesting_limit).
package main
main :: proc() {
	a := 1
	x := a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a + a
	_ = x
}
