// expect-unsupported
// M5: an LLVM intrinsic with no libm equivalent is refused with an explicit diagnostic
// when a program reaches it.
package main

@(default_calling_convention="none")
foreign _ {
	@(link_name="llvm.ctpop.i32")
	pop :: proc(x: i32) -> i32 ---
}

main :: proc() {
	_ = pop(7)
}
