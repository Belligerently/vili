// M7.5: procedure literals and procedures in a static local's compound literal are
// constants (upstream check_is_operand_compound_lit_constant; found by tests/core/text/edit).
package main
import "core:fmt"
S :: struct { n: int }
add1 :: proc(s: ^S) { s.n += 1 }
main :: proc() {
	@(static, rodata)
	ops := [?]proc(s: ^S){
		proc(s: ^S) { s.n *= 10 },
		add1,
		proc(s: ^S) { s.n -= 3 },
	}
	@(static) tbl := [2]struct{name: string, f: proc(s: ^S)}{{"a", add1}, {"b", proc(s: ^S) { s.n = 7 }}}
	s := S{1}
	for op in ops { op(&s) }
	fmt.println(s.n)
	for e in tbl { e.f(&s); fmt.println(e.name, s.n) }
}
