#!/usr/bin/env python3
"""Run the steps of .github/workflows/ci.yml locally on a clean export of the repository
(M5.5 hardening: the workflow is validated without pushing).

    m5.5/scripts/ci_local.py OUT_DIR

The export holds the tracked files and the untracked files that are not ignored, as a
fresh checkout of the working tree would: no `third_party/`, `target/` or `work/`. Each
`run:` block is executed in order with `bash --noprofile --norc -eo pipefail`, as GitHub's
macOS runners do, with RUNNER_TEMP and GITHUB_ENV emulated. Steps that are actions
(`uses:`: checkout, cache) are skipped; the Rust toolchain step is skipped (the local
stable toolchain is used, and nothing is installed). The network clone of the pinned Odin
tree is replaced by a local clone of `third_party/odin`, after checking that it is the
pinned commit; the step's own SHA check still runs. Standard library only; run with
`python3 -I`.
"""

import os
import re
import shutil
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PINNED = "709b1cf510c95f4890976aae2f57e06e2efde230"


def steps(path):
    """(name, run-script) for each step of the single job, in order; None script for `uses:`."""
    lines = open(path).read().split("\n")
    out = []
    i = 0
    while i < len(lines):
        m = re.match(r"^(\s*)- (name|uses): (.*)$", lines[i])
        if not m:
            i += 1
            continue
        indent = len(m.group(1))
        name = m.group(3) if m.group(2) == "name" else "uses " + m.group(3)
        script = None
        j = i + 1
        while j < len(lines) and not re.match(r"^\s{0,%d}- " % indent, lines[j]) and not (lines[j].strip() and len(lines[j]) - len(lines[j].lstrip()) <= indent and not lines[j].lstrip().startswith("#")):
            r = re.match(r"^(\s*)run: \|\s*$", lines[j])
            if r:
                body = []
                k = j + 1
                base = None
                while k < len(lines) and (not lines[k].strip() or len(lines[k]) - len(lines[k].lstrip()) > len(r.group(1))):
                    if lines[k].strip():
                        base = base if base is not None else len(lines[k]) - len(lines[k].lstrip())
                        body.append(lines[k][base:])
                    else:
                        body.append("")
                    k += 1
                script = "\n".join(body).strip() + "\n"
                j = k
                continue
            r = re.match(r"^\s*run: (.+)$", lines[j])
            if r:
                script = r.group(1) + "\n"
            j += 1
        if m.group(2) == "uses":
            script = None
        out.append((name, script))
        i = j
    return out


def export(dest):
    files = subprocess.run(
        ["git", "-C", ROOT, "ls-files", "-z", "--cached", "--others", "--exclude-standard"], check=True, capture_output=True
    ).stdout.decode("utf-8", "surrogateescape").split("\0")
    n = 0
    for rel in sorted(set(f for f in files if f)):
        src = os.path.join(ROOT, rel)
        if not os.path.isfile(src):  # deleted in the working tree
            continue
        dst = os.path.join(dest, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(src, dst)
        n += 1
    return n


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = os.path.abspath(sys.argv[1])
    if out == ROOT or out.startswith(ROOT + os.sep) and not out.startswith(os.path.join(ROOT, "work") + os.sep):
        sys.exit("ci_local: OUT_DIR must be outside the tracked tree (under work/ or elsewhere)")
    shutil.rmtree(out, ignore_errors=True)
    repo, temp = os.path.join(out, "repo"), os.path.join(out, "runner_temp")
    os.makedirs(temp)
    print(f"ci_local: exported {export(repo)} files to {repo}", flush=True)
    odin = os.path.join(ROOT, "third_party", "odin")
    head = subprocess.run(["git", "-C", odin, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    if head != PINNED or subprocess.run(["git", "-C", odin, "status", "--porcelain"], capture_output=True, text=True).stdout.strip():
        sys.exit(f"ci_local: third_party/odin is not the clean pinned commit ({head})")
    genv = os.path.join(temp, "github_env")
    open(genv, "w").close()
    env = {k: v for k, v in os.environ.items() if k not in ("ODIN_ROOT", "CARGO_TARGET_DIR")}
    env.update({"RUNNER_TEMP": temp, "GITHUB_ENV": genv, "CARGO_TERM_COLOR": "never", "CARGO_INCREMENTAL": "0", "CI": "true"})
    failed = []
    for name, script in steps(os.path.join(repo, ".github", "workflows", "ci.yml")):
        if script is None or name == "Rust toolchain":
            print(f"ci_local: skip   {name}", flush=True)
            continue
        script = script.replace("https://github.com/odin-lang/Odin.git", "'" + f"file://{odin}" + "'")
        for line in open(genv).read().splitlines():
            k, _, v = line.partition("=")
            env[k] = v
        t = time.time()
        r = subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script], cwd=repo, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        status = "ok" if r.returncode == 0 else f"FAILED ({r.returncode})"
        print(f"ci_local: {status:6} {name} ({time.time() - t:.0f} s)", flush=True)
        with open(os.path.join(out, "log.txt"), "a") as log:
            log.write(f"===== {name}: {status}\n{r.stdout}\n")
        if r.returncode != 0:
            failed.append(name)
            print("\n".join(r.stdout.splitlines()[-25:]), flush=True)
            break
    print("ci_local: " + ("all steps passed" if not failed else f"failed at: {failed[0]}"), flush=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
