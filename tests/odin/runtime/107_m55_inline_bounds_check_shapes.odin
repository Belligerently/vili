// M5.5: bounds and slice checks branch around the runtime call (the fast path is inline),
// so a checked index or slice creates blocks. Every value held across one must survive:
// operands of min/max/clamp, parallel and compound assignments, ternaries, nested indices.
package main

import "core:fmt"

Kind :: enum { Ordered, Less }

greater :: #force_inline proc(a, b: $E, call: $P, $KIND: Kind) -> bool #no_bounds_check {
	when KIND == .Ordered {
		return a > b
	} else {
		return call(b, a)
	}
}

swap_if :: #force_inline proc(a: []$E, i: int, swap: bool) {
	lo := a[i+1] if swap else a[i]
	hi := a[i]   if swap else a[i+1]
	a[i]   = lo
	a[i+1] = hi
}

order_pair :: proc(a: []$E, i: int, call: $P, $KIND: Kind) {
	swap_if(a, i, greater(a[i], a[i+1], call, KIND))
}

four :: proc(a: []$E, call: $P, $KIND: Kind) {
	order_pair(a, 0, call, KIND)
	order_pair(a, 2, call, KIND)
	if greater(a[1], a[2], call, KIND) {
		a[1], a[2] = a[2], a[1]
		order_pair(a, 1, call, KIND)
	}
}

pair :: proc(a: []int, i: int) -> (int, int) { return a[i], a[i+1] }

main :: proc() {
	a := []int{4, 3, 2, 1}
	four(a, proc(x, y: int) -> bool { return x < y }, .Less)
	b := []int{4, 3, 2, 1}
	four(b, proc(x, y: int) -> bool { return x < y }, .Ordered)
	fmt.println(a, b)

	bal := [4]int{5, 2, 9, 7}
	fmt.println(min(bal[0], bal[1], bal[2], bal[3]), max(bal[3], bal[1]), clamp(bal[2], bal[1], bal[0]))
	bounds := [4]int{0, 1, 2, 3}
	sum: [4]int
	i := 0
	#unroll for k in 0..<4 {
		q := a[bounds[k]:]
		sum[k] += int(q[i] > q[len(q)-1])
	}
	sum[bal[1]] += a[a[0] - 1] * bal[3]
	x, y := pair(a, bal[1])
	a[bal[1] - 1], a[3] = y, x
	c := a[1:3][0] + a[:2][1] + bal[1 if x > y else 2]
	fmt.println(sum, x, y, a, c, a[a[0] - 1:][0], len(a[bal[1]:]))
}
