package main

import "core:fmt"
import g "geom"

main :: proc() {
	v := g.add({3, 0}, {0, 4})
	fmt.println(v, g.length(v))
	g.bump(); g.bump()
	fmt.println(g.bump(), g.counter)
}
