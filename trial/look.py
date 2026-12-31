"""Drives a window of the app that was opened with SIMPLEHARNESS_DRIVEN=1: look.py <process> <tool> [<arguments as JSON>]."""

import base64
import json
import os
import sys
import urllib.request
from pathlib import Path

STATE = json.loads((Path(os.environ["LOCALAPPDATA"]) / "lurq/mcp" / f"{sys.argv[1]}.json").read_text(encoding="utf-8"))
SESSION = {}


def ask(method, params, answer=True):
    body = {"jsonrpc": "2.0", "method": method, "params": params} | ({"id": 1} if answer else {})
    headers = {"Authorization": f"Bearer {STATE['token']}", "Content-Type": "application/json", "Accept": "application/json, text/event-stream", **SESSION}
    with urllib.request.urlopen(urllib.request.Request(STATE["url"], json.dumps(body).encode(), headers), timeout=60) as reply:
        if "Mcp-Session-Id" in reply.headers:
            SESSION["Mcp-Session-Id"] = reply.headers["Mcp-Session-Id"]
        text = reply.read().decode()
    for line in text.splitlines():
        line = line.removeprefix("data:").strip()
        if line.startswith("{") and "id" in json.loads(line):
            return json.loads(line)


ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "trial", "version": "0"}})
ask("notifications/initialized", {}, answer=False)
said = ask("tools/call", {"name": sys.argv[2], "arguments": json.loads(sys.argv[3]) if len(sys.argv) > 3 else {}})
for part in said.get("result", {}).get("content", [said]):
    if part.get("type") == "image":
        file = Path(__file__).parent / "target/try/window.png"
        file.write_bytes(base64.b64decode(part["data"]))
        print(file)
    else:
        print(part.get("text", part))
