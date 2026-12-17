package main

// M5.5 (backlog R-12): untyped constants cast to a union (`U(1)`), `len`/`cap` of enum types,
// mixed untyped `min`/`max`, and type assertions through a pointer to a union or `any`
// (`p.(T)`, `&p.(T)`, the two-value form).
import "core:fmt"
U :: union { int, f64, string }
E :: enum { A, B, C }
S :: enum { X = -2, Y = 5 }
main :: proc() {
	u := U(1)
	v := U("s")
	fmt.println(u, v, len(E), min(E), max(E), max(1, 2.5), min(3, 2.0, 7), len(S), cap(S))
	p := &u
	fmt.println(p.(int))
	more()
}
more :: proc() {
	u: U = 2.5
	p := &u
	f, ok := p.(f64)
	_, bad := p.(string)
	fmt.println(f, ok, bad)
	q := &p.(f64)
	q^ = 9
	fmt.println(u)
	a: any = 7
	pa := &a
	fmt.println(pa.(int))
}
