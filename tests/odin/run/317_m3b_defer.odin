// M3B: defer: last-in first-out order, nested scopes, loops with break and continue,
// interaction with return values and named results.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

counter: int

order :: proc() {
	defer printf("d1\n")
	{
		defer printf("inner\n")
		printf("block\n")
	}
	defer printf("d2\n")
	printf("body\n")
}
loops :: proc() {
	for i in 0..<5 {
		defer printf("end %d\n", i)
		if i == 1 { continue }
		if i == 3 { break }
		printf("iter %d\n", i)
	}
}
early :: proc(x: int) -> int {
	defer counter += 100
	if x > 0 {
		defer counter += 1
		return x * 2
	}
	return counter
}
named :: proc() -> (r: int) {
	defer if r > 0 { r = 99 }
	r = 5
	return
}
named_expr :: proc() -> (r: int) {
	defer r += 1
	return 7
}
snapshot :: proc() -> int {
	x := 10
	defer x = 20
	return x
}
nested_switch :: proc(k: int) {
	defer printf("switch done\n")
	switch k {
	case 1:
		defer printf("case 1 defer\n")
		printf("case 1\n")
	case:
		printf("default\n")
	}
}

main :: proc() {
	order()
	loops()
	printf("%d %d\n", early(4), counter)
	printf("%d %d\n", early(-1), counter)
	printf("%d %d %d\n", named(), named_expr(), snapshot())
	nested_switch(1)
	nested_switch(2)
	if counter > 0 {
		defer printf("if defer\n")
		printf("if body\n")
	}
}
