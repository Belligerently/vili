// M5.5 hardening (R-72): named structure literals may set fields reached through 'using'
// fields (upstream test 3973_valid); typed constants and globals holding a literal of a
// 'using' subtype (an internal error, and wrong static data was possible).
package main
import "core:fmt"

Tile :: struct { name: string, w: int }
Tree :: struct { using tile: Tile, tree_prop: int }
Forest :: struct { density: int, using tree: Tree }
Ground :: struct { extra: int, using tile: Tile, prop: int }

C: Tile : Ground{extra = 9, name = "const", w = 2, prop = 4}
g: Tile = C
gf: Tile = Forest{name = "forest", tree_prop = 1, density = 2}
gs: Tile = Ground{tile = {"plain", 1}, prop = 3}

main :: proc() {
	f := Forest{name = "f", tree_prop = 3, density = 4, w = 5}
	t := Tree{w = 7, tile = {name = "x"}}
	l := C
	fmt.println(f, t, l, C, g, gf, gs)
	fmt.println(f.name, f.w, f.tree.tile.name)
}
