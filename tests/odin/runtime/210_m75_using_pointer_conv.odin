// M7.5: conversions through `using` pointer fields (upstream
// check_is_assignable_to_using_subtype; issue 2039).
package main
import "core:fmt"
V :: struct { get: proc(t: ^V) -> int, k: int }
Foo :: struct { pad: int, using vtable: V }
Fa :: struct { header: [2]int, using foo: ^Foo }
W :: struct { x: u8, using fa: Fa }
get :: proc(t: ^V) -> int { return t.k }
take :: proc(v: ^V) -> int { return v.k * 10 }
takev :: proc(v: V) -> int { return v.k * 100 }
main :: proc() {
	foo := Foo{vtable = {get = get, k = 7}}
	fa := Fa{foo = &foo}
	w := W{fa = fa}
	fmt.println(fa->get(), w->get(), take(fa), take(w), take(&fa), takev(fa), takev(w))
	p: ^Foo = w
	fmt.println(p == &foo, p.k)
	q: ^V = &w
	fmt.println(q == &foo.vtable)
	foo.k = 9
	fmt.println(take(w), takev(&w))
}
