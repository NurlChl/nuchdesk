Nuchdesk used 2454 tokens vs 10166 for Windows-MCP (4.1x fewer).

# Nuchdesk vs Windows-MCP

Date: 2026-12-22. Same scenario for both, on one 1920x1080 screen.
Text tokens are estimates with tiktoken o200k_base (not Claude's tokenizer); image tokens = width*height/750.
Windows-MCP reads one window by switching to it, then taking a Snapshot; its own switch may be refused by
Windows' focus rules, so the harness also brings the window forward (the switch call is still counted).

### nuchdesk 0.1.0

| Step | Calls | Text tokens | Image tokens | Time (ms) | Note |
|---|---:|---:|---:|---:|---|
| 1 desktop overview | 1 | 195 | 0 | 8 |  |
| 2 read fixture window | 1 | 88 | 0 | 54 |  |
| 3 type hello, see result | 1 | 49 | 0 | 337 | typed |
| 4 read Explorer (System32) | 1 | 1526 | 0 | 258 |  |
| 5 read web page (Edge) | 1 | 596 | 0 | 838 |  |
| **Total** | **5** | **2454** | **0** | **1495** | |

tools/list: 8 tools, 9376 chars, about 2668 tokens (sent once per conversation).

### windows-mcp 4.2.11

| Step | Calls | Text tokens | Image tokens | Time (ms) | Note |
|---|---:|---:|---:|---:|---|
| 1 desktop overview | 1 | 2164 | 0 | 577 |  |
| 2 read fixture window | 2 | 1349 | 0 | 11695 |  |
| 3 type hello, see result | 2 | 1377 | 0 | 2123 | typed |
| 4 read Explorer (System32) | 2 | 4633 | 0 | 669 |  |
| 5 read web page (Edge) | 2 | 643 | 0 | 409 |  |
| **Total** | **9** | **10166** | **0** | **15473** | |

tools/list: 21 tools, 30017 chars, about 7783 tokens (sent once per conversation).

Run it yourself on an unlocked desktop, after `cargo build --release --examples --bins`:
`uv run --project bench python bench/compare.py`
