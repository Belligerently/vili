# odin-http (`5e301be`, unmodified) — `examples/minimal`

Built with `ODIN_ROOT=third_party/odin vili build third_party/corpus/odin-http/examples/minimal`
(native backend, default options) against the pinned `core:` (dev-2026-12, `709b1cf`).

| Stage | Result |
|---|---|
| parses | yes |
| checks | yes (after the M7 fixes listed below) |
| compiles | yes |
| links | yes (957,528-byte executable) |
| executes | yes: 8 event-loop threads, accepts on 127.0.0.1:8080 |
| functional check | `m7/scripts/odin_http_probe.sh`: 3 GETs, a POST with a body, two requests on one keep-alive connection, 50 concurrent requests (25 in parallel). All answered `200`, with identical responses from Vili's and official's (`-o:none`) builds (the `date` header masked). |
| tests | odin-http has no test runner that this check uses |

Shutdown (SIGINT, `server_shutdown_on_interrupt`):
- With only sequential requests, Vili's build shut down cleanly ("Server stopped: nil").
- After the 50-request concurrent burst, **both** builds hang in shutdown: official's had 3
  threads report "shutdown: done" and was still looping on connections in the `Closing`
  state after more than 30 s; Vili's had 1 thread done and the same loop. This reproduces
  with official Odin, so it is not counted as a Vili defect. It was not investigated
  further or reported upstream. Thread scheduling makes the number of finished threads vary.

M7 changes this example needed, in the order its build met them: block constants used
before their declaration; indexing through `^string`; composite map keys
(`map[net.Address]int`); `for x in EnumType`; procedure-type specializations with different
parameter names; `auto_cast`; enum arithmetic; atomics and `cpu_relax` (`core:sync`);
order-independent constants inside `when` branches (`core:nbio`); `or_else` with a diverging
call (`core:net`); `offset_of_by_string` including `using`-promoted fields
(`core:container/pool`); `[?]T` literals with indexed elements (`core:log`).

Not checked: the other odin-http examples (client, TLS, routing, ...); HTTPS (needs
OpenSSL); performance under load.
