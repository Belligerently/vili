== GET /
HTTP/1.1 404 
content-length: 0
content-type: text/plain
date: X


== GET /ping
HTTP/1.1 200 
content-length: 4
content-type: text/plain
date: X

pong
== GET /api
HTTP/1.1 200 
content-type: application/json
date: X
transfer-encoding: chunked

{"method":0,"target":"/api","version":{"major":1,"minor":1}}
== GET /index
HTTP/1.1 404 
content-length: 0
content-type: text/html
date: X


== GET /users/bob/comments/7
HTTP/1.1 200 
content-length: 20
content-type: text/plain
date: X

user bob, comment: 7
== GET /cookies
HTTP/1.1 200 
content-length: 3
content-type: text/plain
date: X
set-cookie: Session=123; Expires=X; Max-Age=10; SameSite=Lax; HttpOnly

Yo!
== GET /main.odin
HTTP/1.1 404 
content-length: 0
content-type: text/plain
date: X


== GET /nope
HTTP/1.1 404 
content-length: 0
content-type: text/plain
date: X


== POST /ping
HTTP/1.1 413 
connection: close
content-length: 0
date: X


== 20 concurrent GET /
  20 404
