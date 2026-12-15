package main

import "util"

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	p := util.Point{1, 2}
	printf("%lld %lld\n", util.add(p.x, p.y), util.SCALE * util.counter)
	util.bump(&p)
	util.counter += 1
	printf("%lld %lld %lld\n", p.x, util.counter, util.twice(util.counter))
	q: util.Point = util.origin()
	printf("%lld %lld\n", q.x, q.y)
	k: util.Kind = .B
	printf("%lld %lld\n", i64(k), i64(util.Kind.C))
}
