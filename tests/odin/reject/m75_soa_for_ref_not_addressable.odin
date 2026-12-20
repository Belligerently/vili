// expect-error: not-assignable
// M7.5: `for &v in` over an #soa[N]T value that is not addressable.
package main

V :: struct { x: int }

make_soa :: proc() -> #soa[2]V { return {} }

main :: proc() {
	for &v in make_soa() {
		v.x = 1
	}
}
