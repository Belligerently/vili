// M5.5: `#must_tail` calls are parsed and refused explicitly.
package main
sum :: proc "contextless" (n: int, acc: int) -> int {
	if n == 0 {
		return acc
	}
	return #must_tail sum(n - 1, acc + n)
}
main :: proc() {
	_ = sum(3, 0)
}
