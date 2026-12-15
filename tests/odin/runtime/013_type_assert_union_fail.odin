package main

U :: union { int, string, f64 }

main :: proc() {
	u: U = "hello"
	a: any = 3.5
	x := a.(f64)
	_ = x
	if len(u.(string)) == 5 {
		y := u.(int)
		_ = y
	}
}
