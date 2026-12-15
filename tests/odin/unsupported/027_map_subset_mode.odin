// expect-unsupported
// Maps without '--runtime': the map operations are runtime procedures.
package main

main :: proc() {
	m: map[int]int
	_ = len(m)
	_ = m[1]
}
