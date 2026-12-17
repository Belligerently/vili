// expect-error: branch
// M5.5: "Diverging procedures may not return" (upstream check_return_stmt).
package main

main :: proc() -> ! {
	if true { return }
	for {}
}
