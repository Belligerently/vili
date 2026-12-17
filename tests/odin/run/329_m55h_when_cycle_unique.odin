// M5.5 hardening (R-73): a cycle of global 'when's with exactly one consistent choice is
// decided as upstream decides it, here through a constant declared outside the 'when's.
package main

foreign import libc "system:System"
foreign libc { puts :: proc "c" (s: cstring) -> i32 --- }

when size_of(int) == 8 { Y :: 1 }
when Y == 1 { Z :: 1 } else { int :: i32 }

SIZE :: size_of(uint)
when SIZE == 8 { V :: 1 }
when V == 1 { W :: 2 } else { uint :: u32 }

main :: proc() {
	if Z == 1 && size_of(int) == 8 && SIZE == 8 && W == 2 {
		puts("when cycle ok")
	}
}
