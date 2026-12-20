#+private
package lib
// M7.5: every declaration of a `#+private` file is package-private.
pkg_only :: proc() -> int { return 3 }
