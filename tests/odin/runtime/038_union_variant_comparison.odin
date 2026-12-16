// M5: a union compared with one of its variants (upstream `check_comparison`): the
// variant converts to the union, and the two compare by tag and value. core:os writes
// `read_err == .EOF`. Vili first rejected this; the first fix compiled it to the
// union-against-nil tag test, giving wrong answers (caught by this test).
package main
import "base:runtime"
IO :: enum u32 { None, EOF, Short }
Gen :: enum u32 { None, Bad }
Err :: union #shared_nil { Gen, IO }
Plain :: union { int, IO, string }
say :: proc(b: bool) { runtime.print_string(b ? "T " : "F ") }
main :: proc() {
	e: Err = IO.EOF
	say(e == .EOF); say(e != .EOF); say(e == .Short); say(e == .Bad)
	say(IO.EOF == e); say(e == IO.Short)
	e = nil
	say(e == .EOF); say(e == nil)
	p: Plain = IO.Short
	say(p == .Short); say(p == 3); say(p == "x")
	p = 3
	say(p == 3); say(p == .Short)
	p = "x"
	say(p == "x"); say(p == "y")
	runtime.print_string("\n")
}
