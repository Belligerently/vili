#+private file
package main

helper :: proc "contextless" () -> int { return 1 }

@(init)
init_a :: proc "contextless" () { A = helper() }

// `@(private="package")` widens a declaration of a `#+private file` file back to the package.
@(private="package")
from_a :: proc() -> int { return helper() * 100 }
