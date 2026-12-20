#+private file
package main

helper :: proc "contextless" () -> int { return 2 }

@(init)
init_b :: proc "contextless" () { B = helper() }
