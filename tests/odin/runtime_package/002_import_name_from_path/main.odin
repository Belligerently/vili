package main

// M5 MC-2 regression test: an import without an explicit name is named after the last
// element of its path, not after the imported package's declared name (upstream
// `path_to_entity_name`; `import "core:math/bits"` declares `bits` although the package
// is `math_bits`). Vili used the declared name, refusing core:fmt.

import "core:fmt"
import "text_dir"
import renamed "text_dir"

main :: proc() {
	fmt.println(text_dir.shout("hi"), renamed.shout("there"), text_dir.COUNT)
}
