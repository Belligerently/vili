#!/usr/bin/env python3
"""Drive an ols binary over stdio with a fixed LSP session and print normalized responses.

Usage: lsp_drive.py OLS_BINARY WORKSPACE_DIR ODIN_ROOT OLS_BUILTIN_DIR > out.json
Standard library only. Paths under WORKSPACE_DIR and ODIN_ROOT are replaced by
placeholders so two servers' outputs can be diffed.
"""
import json, os, shutil, subprocess, sys, tempfile, threading, time, urllib.parse

ols, ws_src, odin_root = (os.path.abspath(a) for a in sys.argv[1:4])
# A temporary copy of the workspace, with an `ols.json` naming the Odin root (ols otherwise
# runs `odin root`, which needs `odin` on PATH).
tmp = os.path.realpath(tempfile.mkdtemp(prefix="ols_lsp_"))
ws = os.path.join(tmp, "ws")  # a fixed name: ols labels the package by its directory
os.mkdir(ws)
shutil.copy(os.path.join(ws_src, "main.odin"), ws)
cfg = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "ols.json")))
cfg["odin_root_override"] = odin_root
json.dump(cfg, open(os.path.join(ws, "ols.json"), "w"))
src_path = os.path.join(ws, "main.odin")
src = open(src_path).read()
uri = "file://" + src_path
lines = src.split("\n")

def pos_of(needle, line_hint, offset=0):
    for i, l in enumerate(lines):
        if line_hint in l:
            return {"line": i, "character": l.index(needle) + offset}
    raise SystemExit("needle not found: " + needle)

# Usage line 4th argument: the ols `builtin` folder (ols looks next to its binary otherwise).
builtin = os.path.abspath(sys.argv[4]) if len(sys.argv) > 4 else ""
env = dict(os.environ, ODIN_ROOT=odin_root, OLS_BUILTIN_FOLDER=builtin)
p = subprocess.Popen([ols], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=ws, env=env)

responses, notes = {}, []
def reader():
    f = p.stdout
    while True:
        hdr = b""
        while not hdr.endswith(b"\r\n\r\n"):
            c = f.read(1)
            if not c:
                return
            hdr += c
        n = int([h for h in hdr.decode().split("\r\n") if h.lower().startswith("content-length")][0].split(":")[1])
        msg = json.loads(f.read(n))
        if "id" in msg and "method" not in msg:
            responses[msg["id"]] = msg
        elif "method" in msg:
            notes.append(msg)
            if "id" in msg:  # a server request (workspace/configuration etc.): answer null
                send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
threading.Thread(target=reader, daemon=True).start()

def send(m):
    b = json.dumps(m).encode()
    p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(b) + b)
    p.stdin.flush()

nid = [0]
def request(method, params, timeout=20):
    nid[0] += 1
    i = nid[0]
    send({"jsonrpc": "2.0", "id": i, "method": method, "params": params})
    t0 = time.time()
    while i not in responses:
        if time.time() - t0 > timeout or p.poll() is not None:
            return {"error": "no response (server %s)" % ("exited %s" % p.returncode if p.poll() is not None else "timeout")}
        time.sleep(0.01)
    return responses[i]

def notify(method, params):
    send({"jsonrpc": "2.0", "method": method, "params": params})

out = []
r = request("initialize", {"processId": os.getpid(), "rootUri": "file://" + ws, "rootPath": ws,
            "capabilities": {"textDocument": {"hover": {"contentFormat": ["markdown", "plaintext"]},
                                               "completion": {"completionItem": {"snippetSupport": False}}}},
            "workspaceFolders": [{"uri": "file://" + ws, "name": "ws"}]})
out.append(("initialize.capabilities", sorted((r.get("result") or {}).get("capabilities", {}).keys())))
notify("initialized", {})
notify("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "odin", "version": 1, "text": src}})
td = {"uri": uri}
cases = [
    ("hover make_shape", "textDocument/hover", pos_of("make_shape", "sq := make_shape", 2)),
    ("hover describe", "textDocument/hover", pos_of("describe", "fmt.println(describe", 2)),
    ("hover fmt.println", "textDocument/hover", pos_of("println", "fmt.println(c)", 2)),
    ("hover strings.concatenate", "textDocument/hover", pos_of("concatenate", "strings.concatenate", 3)),
    ("definition strings.concatenate", "textDocument/definition", pos_of("concatenate", "strings.concatenate", 3)),
    ("hover len (builtin)", "textDocument/hover", pos_of("len", "n := len(", 1)),
    ("definition describe", "textDocument/definition", pos_of("describe", "fmt.println(describe", 2)),
    ("definition Shape", "textDocument/definition", pos_of("Shape", "return Shape{", 1)),
    ("completion sq.", "textDocument/completion", pos_of("sq.", "\tsq.", 3)),
    ("signatureHelp make_shape", "textDocument/signatureHelp", pos_of("(", "sq := make_shape", 1)),
    ("references sq", "textDocument/references", pos_of("sq", "sq := make_shape", 0)),
]
for name, method, pos in cases:
    params = {"textDocument": td, "position": pos}
    if method == "textDocument/references":
        params["context"] = {"includeDeclaration": True}
    out.append((name, request(method, params).get("result", "ERROR")))
out.append(("documentSymbol", request("textDocument/documentSymbol", {"textDocument": td}).get("result", "ERROR")))
out.append(("formatting", request("textDocument/formatting", {"textDocument": td, "options": {"tabSize": 4, "insertSpaces": False}}).get("result", "ERROR")))
st = request("textDocument/semanticTokens/full", {"textDocument": td}).get("result", "ERROR")
out.append(("semanticTokens.count", len(st.get("data", [])) if isinstance(st, dict) else st))
diag = [n for n in notes if n.get("method") == "textDocument/publishDiagnostics"]
out.append(("diagnostic notifications", len(diag)))
request("shutdown", None)
notify("exit", None)
try:
    p.wait(timeout=10)
except subprocess.TimeoutExpired:
    p.kill()
out.append(("exit code", p.returncode))

def norm(x):
    if isinstance(x, str):
        if x.startswith("file://"):
            x = urllib.parse.unquote(x)
        return x.replace(ws, "<WS>").replace(odin_root, "<ODIN_ROOT>")
    if isinstance(x, list):
        return [norm(v) for v in x]
    if isinstance(x, dict):
        return {k: norm(v) for k, v in sorted(x.items())}
    return x
# ols returns references and document symbols in an order that varies from run to run
# (map iteration; observed with the official build too), so lists are compared sorted.
def canon(k, v):
    if k.startswith("references") or k == "documentSymbol":
        return sorted(v, key=lambda x: json.dumps(x, sort_keys=True)) if isinstance(v, list) else v
    return v
json.dump([[k, canon(k, norm(v))] for k, v in out], sys.stdout, indent=1, sort_keys=True)
shutil.rmtree(tmp, ignore_errors=True)
print()
