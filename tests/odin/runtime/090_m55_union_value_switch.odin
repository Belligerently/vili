package main

// M5.5: a value `switch` on a union compares variants; equal constants of different
// variants are distinct cases (`core:bufio`).
import "core:fmt"
IoErr :: enum { None, EOF, Short }
Extra :: enum { Bad = 1, Huge }
E :: union #shared_nil { IoErr, Extra }
f :: proc(e: E) -> string {
	switch e {
	case .EOF, nil: return "eof-or-nil"
	case .Short:    return "short"
	case Extra.Bad: return "bad"
	case:           return "other"
	}
}
main :: proc() {
	fmt.println(f(nil), f(IoErr.EOF), f(IoErr.Short), f(Extra.Bad), f(Extra.Huge), f(IoErr.None))
}
