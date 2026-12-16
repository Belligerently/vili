// expect-error: redeclared
// M5: one foreign link name declared with two different procedure types (upstream refuses;
// Vili used to stop with an internal error while lowering).
package main
foreign import libc "system:System"
foreign libc {
	@(link_name="abs") a1 :: proc(x: i32) -> i32 ---
	@(link_name="abs") a2 :: proc(x: i64) -> i64 ---
}
main :: proc() { _ = a1(1); _ = a2(2) }
