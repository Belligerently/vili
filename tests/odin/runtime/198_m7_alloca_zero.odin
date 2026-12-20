// vili-backends: native, native-baseline
// M7 audit: intrinsics.alloca with a constant size 0 failed to encode in the native backend
// (the zero register where `add` reads register 31 as sp).
package main
import "core:fmt"
import "base:intrinsics"
main :: proc() {
	q := intrinsics.alloca(0, 16)
	fmt.println(uintptr(q) % 16)
}
