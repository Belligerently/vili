// M3B regression (found by `difftest layout`): a union whose single variant is pointer-like
// (including rawptr, cstring and multi-pointers) has no tag; nil is its nil state.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

UR :: union { rawptr }
UP :: union { ^int }
UC :: union { cstring }
UM :: union { [^]u8 }
DR :: distinct rawptr
UD :: union { DR }
U2 :: union { rawptr, int }

main :: proc() {
	printf("%lld %lld %lld %lld %lld %lld\n", size_of(UR), size_of(UP), size_of(UC), size_of(UM), size_of(UD), size_of(U2))
	x := 5
	u: UR
	printf("%d\n", u == nil ? 1 : 0)
	u = rawptr(&x)
	p, ok := u.(rawptr)
	printf("%d %d\n", ok ? 1 : 0, (^int)(p)^)
	u = nil
	_, ok = u.(rawptr)
	printf("%d\n", ok ? 1 : 0)
	switch v in u {
	case rawptr: printf("ptr\n")
	case: printf("nil case\n")
	}
}
