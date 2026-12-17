package main

// M5.5: triple-quoted string literals, raw and escaped, with the indentation of the
// closing delimiter removed (upstream `unquote_string_triple`, `core:rexcode`).
import "core:fmt"
A :: ```
	line one
	  indented

	last \n raw
	```
B :: """
    esc\ttab "q" \"x\"

    end
    """
C :: """single "line" é"""
D :: ```single `x` raw```
E :: ""
main :: proc() {
	fmt.printf("[%s]\n[%s]\n[%s]\n[%s]\n[%s]\n", A, B, C, D, E)
	fmt.println(len(A), len(B), len(E))
}
