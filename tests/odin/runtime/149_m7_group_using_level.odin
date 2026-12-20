// M7 (ols clone.odin): a procedure group call whose argument converts to two members' parameters through 'using' picks the member with fewer 'using' levels (upstream distance 4 + level), also under auto_cast.
package main

import "core:fmt"

Node :: struct { id: int }
Expr :: struct { using node: Node, e: int }
Ident :: struct { using expr: Expr, name: string }

f_node :: proc(n: ^Node) -> ^Node { fmt.println("node"); return n }
f_expr :: proc(n: ^Expr) -> ^Expr { fmt.println("expr"); return n }
f :: proc { f_node, f_expr }

main :: proc() {
	i: Ident
	_ = f(&i)
	p: ^Ident = auto_cast f(&i)
	_ = p
	e: Expr
	_ = f(&e)
	n: Node
	_ = f(&n)
}
