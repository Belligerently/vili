// M5.5 hardening (R-73): switches the duplicate-case check must still accept. 0.0 and -0.0
// are different cases, union variants may share a value, the exclusive end of a range is
// not a case value, and a switch without a tag has no duplicate check.
package main

import "core:fmt"

U :: union { int, i8 }

main :: proc() {
	for f in ([?]f64{0.0, -0.0, 1}) {
		switch f {
		case 0.0:  fmt.println("zero")
		case -0.0: fmt.println("negative zero")
		case:      fmt.println("other", f)
		}
	}
	for u in ([?]U{int(1), i8(1), int(2)}) {
		switch u {
		case int(1): fmt.println("int one")
		case i8(1):  fmt.println("i8 one")
		case:        fmt.println("other")
		}
	}
	for i in 0 ..< 7 {
		switch i {
		case 1 ..< 5: fmt.print("r")
		case 5:       fmt.print("five")
		case:         fmt.print(".")
		}
	}
	fmt.println()
	x := 1
	switch {
	case x == 1: fmt.println("first")
	case x == 1: fmt.println("second")
	}
	s := "b"
	switch s {
	case "a", "c": fmt.println("ac")
	case "b":      fmt.println("b")
	}
}
