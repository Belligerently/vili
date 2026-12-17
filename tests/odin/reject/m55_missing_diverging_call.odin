// expect-error: missing-return
// M5.5 (fuzzing): a procedure declared `-> !` that can reach its end is refused, as
// upstream does ("Missing diverging call"); Vili lowered it into a terminated block.
package main

foo :: proc() -> ! {
	x := 1
	_ = x
}

main :: proc() {
	if false { foo() }
}
