package main

// M5.5: `#partial label: switch` (`core:text/regex`).
import "core:fmt"
E :: enum { A, B, C }
main :: proc() {
	for e in ([]E{.A, .B, .C}) {
		#partial lbl: switch e {
		case .A: fmt.println("a"); break lbl
		case .B: fmt.println("b")
		}
	}
}
