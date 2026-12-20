// M7.5: constant aggregates (arrays, enumerated arrays, nested arrays, arrays of strings
// and floats) as the values of polymorphic constant parameters (upstream issue 7566).
// Instances are told apart by value: a `@(static)` counter inside the procedure is per
// instance, so the counts show which calls share one (the same value spelt differently
// shares an instance; a different value does not).
package main

import "core:fmt"

Dim :: enum{ C, F }
Dims :: [Dim]int
Arr2 :: [2][2]int

G :: Dims{.C = 1, .F = 2}

get_dims :: proc($dims: Dims) -> Dims {
	#assert(len(dims) == 2)
	return dims
}

make_and_check :: proc($A, $I: int) -> Dims {
	dims :: Dims{.C = I, .F = A}
	return get_dims(dims)
}

make_inline :: proc($A, $I: int) -> Dims {
	return get_dims(Dims{.C = I, .F = A})
}

count3 :: proc($v: [3]int) -> ([3]int, int) {
	@(static) calls: int
	calls += 1
	return v, calls
}

count_arr2 :: proc($v: Arr2) -> (Arr2, int) {
	@(static) calls: int
	calls += 1
	return v, calls
}

make_nested :: proc($A: int) -> (Arr2, int) {
	a :: Arr2{{A, 1}, {2, A}}
	return count_arr2(a)
}

names :: proc($s: [2]string) -> (string, int) {
	@(static) calls: int
	calls += 1
	return s[1], calls
}

floats :: proc($f: [2]f64) -> (f64, int) {
	@(static) calls: int
	calls += 1
	return f[0] + f[1], calls
}

main :: proc() {
	fmt.println(get_dims(G), get_dims(Dims{.C = 3, .F = 4}))
	fmt.println(make_and_check(2, 2), make_and_check(3, 3))
	fmt.println(make_inline(4, 5), make_inline(6, 7))
	fmt.println(make_nested(8))
	fmt.println(make_nested(9))
	fmt.println(make_nested(8))

	// Same value, spelt differently: one instance (counts 1, 2, 3).
	K :: [3]int{1, 0, 0}
	fmt.println(count3([3]int{1, 0, 0}))
	fmt.println(count3(K))
	fmt.println(count3([3]int{0 = 1, 1 = 0, 2 = 0}))
	// Different values: new instances.
	fmt.println(count3([3]int{1, 2, 0}))
	fmt.println(count3([3]int{0, 0, 1}))
	fmt.println(count_arr2({{1, 2}, {3, 4}}))
	fmt.println(count_arr2({{1, 2}, {3, 4}}))

	fmt.println(names({"a", "b"}))
	fmt.println(names({"a", "b"}))
	fmt.println(names({"a", "c"}))
	fmt.println(floats({1.5, 2}))
	fmt.println(floats({1.5, 2.0}))
	fmt.println(floats({1.5, 2.25}))
}
