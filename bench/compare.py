"""Token and latency comparison: Nuchdesk vs Windows-MCP.

Run from the repo root, on an unlocked interactive desktop:
    uv run --project bench python bench/compare.py

It opens its own windows (the Nuchdesk test fixture, an Explorer window on
C:\\Windows\\System32 and an Edge InPrivate window on example.com) and closes
them afterwards. It never types into or reads any other app on purpose; the
"desktop overview" steps do list every window title, locally.

Only counts are written to bench/results.md, never the text the servers return.
"""

import asyncio
import base64
import datetime
import io
import json
import os
import re
import subprocess
import sys
import time

import tiktoken
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

sys.path.insert(0, os.path.dirname(__file__))
import winutil  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NUCHDESK = os.path.join(ROOT, "target", "release", "nuchdesk.exe")
FIXTURE = os.path.join(ROOT, "target", "release", "examples", "fixture.exe")
ENC = tiktoken.get_encoding("o200k_base")


def count(result):
    """(text tokens, image tokens, all text) of one tool result."""
    text, img = [], 0
    for c in result.content:
        if c.type == "text":
            text.append(c.text)
        elif c.type == "image":
            w, h = image_size(base64.b64decode(c.data))
            img += w * h // 750
    joined = "\n".join(text)
    return len(ENC.encode(joined)), img, joined


def image_size(data):
    """Width and height of a PNG or JPEG, read from its header."""
    if data.startswith(b"\x89PNG\r\n\x1a\n"):
        return int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")
    if data.startswith(b"\xff\xd8"):
        i = 2
        while i + 9 <= len(data) and data[i] == 0xFF:
            marker = data[i + 1]
            if 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
                return int.from_bytes(data[i + 7 : i + 9], "big"), int.from_bytes(data[i + 5 : i + 7], "big")
            i += 2 + int.from_bytes(data[i + 2 : i + 4], "big")
    raise ValueError("not a PNG or JPEG")


class Meter:
    def __init__(self, session):
        self.s = session
        self.rows = {}

    async def call(self, step, tool, args):
        t = time.perf_counter()
        try:
            r = await self.s.call_tool(tool, args)
        except Exception as e:  # a failed call still costs a round trip
            print(f"  {tool} failed: {e}", file=sys.stderr)
            r = None
        ms = (time.perf_counter() - t) * 1000
        tt, it, text = count(r) if r else (0, 0, "")
        row = self.rows.setdefault(step, {"text": 0, "image": 0, "ms": 0.0, "calls": 0, "note": ""})
        row["text"] += tt
        row["image"] += it
        row["ms"] += ms
        row["calls"] += 1
        return text


async def tools_size(session):
    tools = (await session.list_tools()).tools
    blob = json.dumps([t.model_dump(mode="json", exclude_none=True, by_alias=True) for t in tools])
    return len(tools), len(blob), len(ENC.encode(blob))


def server(cmd, args):
    env = dict(os.environ, ANONYMIZED_TELEMETRY="false")
    return stdio_client(StdioServerParameters(command=cmd, args=args, env=env))


async def run_nuchdesk(wins):
    async with server(NUCHDESK, []) as (r, w), ClientSession(r, w) as s:
        info = await s.initialize()
        m = Meter(s)
        overview = await m.call("1 desktop overview", "look", {})

        def wid(title):
            key = title.split(" - ")[0]  # titles may hold invisible characters the overview escapes
            for line in overview.splitlines():
                if line.startswith("w") and f'"{key}' in line:
                    return line.split(" ", 1)[0]
            raise RuntimeError(f"{title!r} not in overview")

        fx = await m.call("2 read fixture window", "look", {"win": wid(wins["fixture"])})
        edit = next(l.split()[0] for l in fx.splitlines() if " doc " in l or " edit " in l)
        out = await m.call("3 type hello, see result", "act", {"win": wid(wins["fixture"]), "steps": [{"type": {"text": "hello", "into": edit}}]})
        m.rows["3 type hello, see result"]["note"] = "typed" if "hello" in out else "NOT VERIFIED"
        await m.call("4 read Explorer (System32)", "look", {"win": wid(wins["explorer"])})
        await m.call("5 read web page (Edge)", "look", {"win": wid(wins["edge"])})
        return f"{info.server_info.name} {info.server_info.version}", m.rows, await tools_size(s)


async def run_windows_mcp(wins, handles):
    async with server("uvx", ["windows-mcp", "serve"]) as (r, w), ClientSession(r, w) as s:
        info = await s.initialize()
        m = Meter(s)

        async def read(step, key, **snap):
            await m.call(step, "App", {"mode": "switch", "name": wins[key]})
            winutil.focus(handles[key])  # Windows-MCP's own switch can be refused by Windows
            return await m.call(step, "Snapshot", snap)

        await m.call("1 desktop overview", "Snapshot", {})
        fx = await read("2 read fixture window", "fixture")
        label = None
        for line in fx.replace("\\n", "\n").splitlines():
            if re.search(r"\b(edit|document)\b", line, re.I) and "[#" in line:
                label = int(re.search(r"\[#(\d+)\]", line).group(1))
                break
        step = "3 type hello, see result"
        if label is None:
            m.rows.setdefault(step, {"text": 0, "image": 0, "ms": 0.0, "calls": 0, "note": ""})["note"] = "edit box not found"
        else:
            await m.call(step, "Type", {"label": label, "text": "hello"})
            out = await m.call(step, "Snapshot", {})
            m.rows[step]["note"] = "typed" if "hello" in out else "NOT VERIFIED"
        await read("4 read Explorer (System32)", "explorer")
        await read("5 read web page (Edge)", "edge", use_dom=True)
        return f"{info.server_info.name} {info.server_info.version}", m.rows, await tools_size(s)


def open_windows():
    before = winutil.windows()
    procs = [subprocess.Popen([FIXTURE])]
    subprocess.Popen(["explorer.exe", r"C:\Windows\System32"])
    subprocess.Popen(["cmd", "/c", "start", "", "msedge", "--inprivate", "--new-window", "https://example.com"])
    handles, titles = {}, {}
    for key, needle in [("fixture", "Nuchdesk Fixture"), ("explorer", "System32"), ("edge", "Example Domain")]:
        h, t = winutil.wait_new(before, needle, timeout=20)
        handles[key], titles[key] = h, t
    time.sleep(1.5)
    return procs, handles, titles


def table(name, rows, tools):
    out = [f"### {name}", "", "| Step | Calls | Text tokens | Image tokens | Time (ms) | Note |", "|---|---:|---:|---:|---:|---|"]
    tot = {"calls": 0, "text": 0, "image": 0, "ms": 0.0}
    for step in sorted(rows):
        r = rows[step]
        out.append(f"| {step} | {r['calls']} | {r['text']} | {r['image']} | {r['ms']:.0f} | {r['note']} |")
        for k in tot:
            tot[k] += r[k]
    out.append(f"| **Total** | **{tot['calls']}** | **{tot['text']}** | **{tot['image']}** | **{tot['ms']:.0f}** | |")
    out += ["", f"tools/list: {tools[0]} tools, {tools[1]} chars, about {tools[2]} tokens (sent once per conversation).", ""]
    return out, tot["text"] + tot["image"]


async def main():
    procs, handles, titles = open_windows()
    try:
        od = await run_nuchdesk(titles)
        # A fresh fixture so Windows-MCP sees the same starting state.
        procs[0].kill()
        winutil.close(handles["fixture"])
        before = winutil.windows()
        procs[0] = subprocess.Popen([FIXTURE])
        handles["fixture"], titles["fixture"] = winutil.wait_new(before, "Nuchdesk Fixture")
        time.sleep(1.0)
        wm = await run_windows_mcp(titles, handles)
    finally:
        for p in procs:
            p.kill()
        for key in ("explorer", "edge"):
            winutil.close(handles[key])

    od_lines, od_total = table(od[0], od[1], od[2])
    wm_lines, wm_total = table(wm[0], wm[1], wm[2])
    verdict = (
        f"Nuchdesk used {od_total} tokens vs {wm_total} for Windows-MCP ({wm_total / max(od_total, 1):.1f}x fewer)."
        if od_total < wm_total
        else f"FAIL: Nuchdesk did NOT use fewer tokens ({od_total} vs {wm_total})."
    )
    doc = [
        verdict,
        "",
        "# Nuchdesk vs Windows-MCP",
        "",
        f"Date: {datetime.date.today()}. Same scenario for both, on one 1920x1080 screen.",
        "Text tokens are estimates with tiktoken o200k_base (not Claude's tokenizer); image tokens = width*height/750.",
        "Windows-MCP reads one window by switching to it, then taking a Snapshot; its own switch may be refused by",
        "Windows' focus rules, so the harness also brings the window forward (the switch call is still counted).",
        "",
        *od_lines,
        *wm_lines,
    ]
    path = os.path.join(ROOT, "bench", "results.md")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(doc))
    print("\n".join(doc))


if __name__ == "__main__":
    asyncio.run(main())
