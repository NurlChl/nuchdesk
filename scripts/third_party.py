"""Write the licenses of every crate inside nuchdesk.exe to one text file.

    python scripts/third_party.py <output file>
"""

import json
import pathlib
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
NAMES = ("license", "licence", "copying", "notice", "unlicense", "copyright")

meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", TARGET],
    check=True, capture_output=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Everything reachable through normal dependencies ends up in the exe;
# build and test tools do not.
root = meta["resolve"]["root"]
seen, todo = {root}, [root]
while todo:
    for dep in nodes[todo.pop()]["deps"]:
        if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
            seen.add(dep["pkg"])
            todo.append(dep["pkg"])
seen.remove(root)

texts, plain = {}, []
for p in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    folder = pathlib.Path(p["manifest_path"]).parent
    label = f"{p['name']} {p['version']} ({p['license'] or 'see file'}) {p['repository'] or ''}".strip()
    files = [f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(NAMES)]
    files += [f for d in ("LICENSES", "licenses") if (folder / d).is_dir() for f in (folder / d).iterdir() if f.is_file()]
    if p["license_file"]:
        files.append(folder / p["license_file"])
    found = {f.read_text("utf-8", "replace").replace("\r\n", "\n").strip() for f in files}
    for text in found:
        texts.setdefault(text, []).append(label)
    if not found:
        plain.append(label)

line = "=" * 78
out = [f"Nuchdesk includes the {len(seen)} open source packages below. Thank you to their authors."]
for text, users in sorted(texts.items(), key=lambda t: t[1][0]):
    out.append(f"{line}\n" + "\n".join(users) + f"\n{line}\n\n{text}")
out.append(f"{line}\nPackages that ship no license file; their stated license applies:\n{line}\n\n" + "\n".join(plain))
pathlib.Path(sys.argv[1]).write_text("\n\n".join(out) + "\n", "utf-8", newline="\n")
print(f"{len(seen)} packages, {len(texts)} texts, {len(plain)} without a file")
