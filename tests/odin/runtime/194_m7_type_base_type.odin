// M7: intrinsics.type_base_type (upstream base_type).
package main

import "core:fmt"
import "base:intrinsics"

Meters :: distinct f64
Vec :: [3]Meters
Named :: Vec
S :: struct { a: int }
D :: distinct S

main :: proc() {
	fmt.println(typeid_of(intrinsics.type_base_type(Meters)), typeid_of(intrinsics.type_base_type(Named)), typeid_of(intrinsics.type_base_type(int)))
	x: intrinsics.type_base_type(D) = {a = 3}
	fmt.println(x, size_of(intrinsics.type_base_type(D)), intrinsics.type_base_type(D) == intrinsics.type_base_type(S), D == S)
}
