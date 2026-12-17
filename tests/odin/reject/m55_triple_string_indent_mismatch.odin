// expect-error: syntax
// M5.5: indentation that differs in kind (tab vs space) from the closing delimiter's.
package main

X :: """
  	b
 	"""

main :: proc() {}
