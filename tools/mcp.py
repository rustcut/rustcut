#!/usr/bin/env python3
"""Use the tools of `rustcut mcp` by hand: tools/mcp.py target/debug/rustcut mcp [FILE], then a line for each call: the name of the tool and
its arguments as JSON. "sleep 2" waits. Pictures are written to shots/look-N.jpg."""
import base64
import json
import subprocess
import sys
import time

p = subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)


def ask(n, method, params):
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params}) + "\n")
    p.stdin.flush()
    return json.loads(p.stdout.readline())


hello = {"name": "claude-code", "title": "Claude Code", "version": "1"}
ask(0, "initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": hello})
for n, line in enumerate(sys.stdin, 1):
    tool, _, args = line.strip().partition(" ")
    if tool == "sleep":
        time.sleep(float(args))
    elif tool:
        r = ask(n, "tools/call", {"name": tool, "arguments": json.loads(args or "{}")})
        r = r.get("result", r)
        for c in r.get("content", [r]):
            if c.get("type") == "image":
                open(f"shots/look-{n}.jpg", "wb").write(base64.b64decode(c["data"]))
                print(f"shots/look-{n}.jpg", flush=True)
            else:
                print("ERROR " * bool(r.get("isError")) + c.get("text", str(c)), flush=True)
p.stdin.close()
p.wait()
