"""Pack nuchdesk.exe as an MSIX for the Microsoft Store (needs the Windows SDK).

    python scripts/make_msix.py target/release/nuchdesk.exe dist-store
    python scripts/make_msix.py target/release/nuchdesk.exe dist-store --test

--test uses a made-up identity, to check the package before packaging/store.toml
is filled in. The package is not signed: the Store signs it.
"""

import argparse
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from xml.sax.saxutils import escape

ROOT = Path(__file__).resolve().parent.parent
KITS = Path(r"C:\Program Files (x86)\Windows Kits\10\bin")
TEST = {"name": "NuchdeskTest", "publisher": "CN=NuchdeskTest", "publisher_display_name": "Nuchdesk test"}


def store_version(version):
    """The Store refuses a first number of 0 and keeps the fourth for itself, so
    0.3.0 becomes 1.3.0.0 and 1.0.0 becomes 2.0.0.0: later stays later."""
    major, minor, patch = map(int, version.split("."))
    return f"{major + 1}.{minor}.{patch}.0"


def tool(name):
    found = sorted(KITS.glob(f"10.*/x64/{name}"), key=lambda p: [int(n) for n in p.parts[-3].split(".")])
    if not found:
        sys.exit(f"{name} not found: install the Windows SDK")
    return found[-1]


def run(*args):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, errors="replace")
    if r.returncode:
        sys.exit(f"{Path(args[0]).name} failed:\n{r.stdout}{r.stderr}")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("exe", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--test", action="store_true")
    a = p.parse_args()

    identity = TEST if a.test else tomllib.loads((ROOT / "packaging/store.toml").read_text("utf-8"))
    empty = [k for k in TEST if not identity.get(k)]
    if empty:
        sys.exit(f"packaging/store.toml: fill in {', '.join(empty)} (or use --test)")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["package"]["version"]

    a.out.mkdir(parents=True, exist_ok=True)
    msix = a.out / f"nuchdesk-{version}{'-test' if a.test else ''}.msix"
    with tempfile.TemporaryDirectory() as tmp:
        files = Path(tmp) / "files"
        files.mkdir()
        shutil.copy(a.exe, files / "nuchdesk.exe")
        shutil.copy(ROOT / "LICENSE", files)
        shutil.copytree(ROOT / "packaging/images", files / "images")
        run(sys.executable, ROOT / "scripts/third_party.py", files / "THIRD-PARTY-LICENSES.txt")
        manifest = (ROOT / "packaging/AppxManifest.xml").read_text("utf-8")
        for key, value in {**{k: identity[k] for k in TEST}, "version": store_version(version)}.items():
            manifest = manifest.replace("{" + key + "}", escape(value, {'"': "&quot;"}))
        (files / "AppxManifest.xml").write_text(manifest, "utf-8")
        # The index that lets Windows pick the sharpest icon.
        config = Path(tmp) / "priconfig.xml"
        run(tool("makepri.exe"), "createconfig", "/cf", config, "/dq", "en-US", "/pv", "10.0.0", "/o")
        # By default the 200% icons go to a second index, which only bundles use.
        text = config.read_text("utf-8-sig")
        config.write_text(re.sub(r"<packaging>.*?</packaging>", "", text, flags=re.S), "utf-8")
        run(tool("makepri.exe"), "new", "/pr", files, "/cf", config, "/mn", files / "AppxManifest.xml", "/of", files / "resources.pri", "/o")
        if len(list(files.glob("*.pri"))) != 1:
            sys.exit("makepri split the icon index")
        run(tool("makeappx.exe"), "pack", "/d", files, "/p", msix, "/o")
    print(f"{msix} ({msix.stat().st_size // 1024} KB), package version {store_version(version)}")


if __name__ == "__main__":
    main()
