// M7.5 (found by the tests/core sweep, tests/core/image): an `@(init, private="file")`
// procedure of a library package (from a collection) never ran. Vili resolves library
// declarations on demand and looked for the roots (`@(init)`, `@(fini)`, `@(require)`,
// `@(export)`) only in the package scope, not in file scopes. core:image/jpeg fills its
// `zigzag_masks` table in such a procedure; with the table zero, refinement scans of
// progressive JPEGs were skipped and the images decoded wrongly.
package main

import "core:fmt"
import "core:hash"
import "core:image"
import "core:image/jpeg"

main :: proc() {
	w, h := 64, 48
	img := image.Image{width = w, height = h, channels = 1, depth = 8}
	resize(&img.pixels, w * h)
	defer delete(img.pixels)
	for y in 0 ..< h {
		for x in 0 ..< w {
			img.pixels[y * w + x] = u8(255 * ((x + y) & 1))
		}
	}
	for profile in ([?]jpeg.Profile{.Baseline, .Progressive}) {
		buf: [dynamic]u8
		defer delete(buf)
		err := jpeg.save(&buf, &img, {}, 50, .S444, profile, {})
		out, lerr := jpeg.load(buf[:], {.do_not_expand_channels})
		fmt.println(profile, err, len(buf), hash.crc32(buf[:]), lerr, hash.crc32(out.pixels[:]))
		jpeg.destroy(out)
	}
}
