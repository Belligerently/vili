// M5.5 hardening (R-72): a pointer to a 'using' subtype satisfies a '$T/^Base'
// specialization, with T the argument's type (upstream test poly_using_subtype).
package main
import "core:fmt"

Node  :: struct { id: int }
Expr  :: struct { using node: Node, e: int }
Ident :: struct { using expr: Expr, name: string }

slice_of :: proc(nodes: []$T/^Node) -> typeid { return T }
ptr_of   :: proc(node: $T/^Node) -> int { return node.id }
multi_of :: proc(node: $T/[^]Node) -> typeid { return T }

group_node :: proc(node: $T/^Node) -> string { return "node" }
group_int  :: proc(node: ^int) -> string { return "int" }
group      :: proc{group_node, group_int}

main :: proc() {
	exprs:  []^Expr
	idents: []^Ident
	e := Expr{id = 5}
	id := Ident{id = 7}
	m:      [^]Expr
	i:      int
	fmt.println(slice_of(exprs), slice_of(idents), ptr_of(&e), ptr_of(&id), multi_of(m))
	fmt.println(group(&e), group(&i))
}
