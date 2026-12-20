// M7 (ols core:encoding/cbor 'err_conv(_decode_tiny_simple(add))'): a group member whose parameters beyond a multi-value argument's results have no default does not match, so the call is not ambiguous.
package main

import "core:fmt"

DE :: enum { None, Bad }
EE :: enum { None, Worse }
IOE :: enum { None, Eof }
DErr :: union #shared_nil { IOE, DE }
EErr :: union #shared_nil { IOE, EE }
UErr :: union #shared_nil { IOE, DE, ^int }
MErr :: union #shared_nil { IOE, EE, ^int }

e1 :: proc(err: EErr) -> MErr { return nil }
e2 :: proc(v: $T, v2: $T2, err: EErr) -> (T, T2, MErr) { return v, v2, nil }
d1 :: proc(err: DErr) -> UErr { return nil }
dp :: proc(v: $T, err: DErr) -> (T, UErr) { return v, nil }
d2 :: proc(v: $T, v2: $T2, err: DErr) -> (T, T2, UErr) { return v, v2, nil }
conv :: proc { e1, e2, d1, dp, d2 }

f :: proc(x: int) -> (int, DE) { return x, nil }

use :: proc(x: int) -> (r: int, err: UErr) {
	r = conv(f(x)) or_return
	return
}

main :: proc() {
	fmt.println(use(4))
}
