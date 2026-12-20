// M7.5: a union compared with a value of a union that is one of its variants
// (tests/core/archive). The first fix compared the two unions' bytes directly; this test
// covers both operand orders, nil, and other variants.
package main
import "core:fmt"
GE :: enum { None, Canceled, Other }
AE :: enum { None, Oom }
CErr :: union #shared_nil { GE, AE }
IOE :: enum { None, Eof }
ZErr :: union #shared_nil { GE, CErr, IOE }
S2 :: union { CErr, string }
main :: proc() {
	e: ZErr = CErr(GE.Canceled)
	fmt.println(e == CErr(GE.Canceled), e == CErr(GE.Other), e == ZErr(CErr(AE.Oom)))
	c := CErr(GE.Canceled)
	fmt.println(c == GE.Canceled, c == GE.Other, e == GE.Canceled)
	y: ZErr = c
	fmt.println(e == y, e == ZErr(c), e == c, c == e, c != e)
	s: S2 = c
	fmt.println(c == s, s == c, c != s)
	s = "x"
	fmt.println(c == s, c != s)
	var: S2
	fmt.println(var == CErr(nil))
}
