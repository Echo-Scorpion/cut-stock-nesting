"""Rebuild the locked dependency section, preserving Rust's distribution notices."""
import argparse
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
NOTICES = ROOT / "THIRD_PARTY_NOTICES.txt"
BREAK = "-"*64 + "\n\n"
RUST = BREAK + "Rust standard library  /  https://github.com/rust-lang/rust"


def render(old):
    header, marker, tail = old.partition(RUST)
    if not marker or not tail.strip() or BREAK not in header:
        raise ValueError("Missing prebuilt Rust standard library notices.")
    header = header.split(BREAK)[0]
    packages = json.loads(subprocess.check_output(
        ["cargo","metadata","--format-version","1","--locked","--offline"], cwd=ROOT))["packages"]
    sections = []
    for p in sorted(packages,key=lambda p:(p["name"],p["version"])):
        if p["source"] is None:
            continue
        root = Path(p["manifest_path"]).parent
        if "MIT" not in p["license"] or not p["repository"]:
            raise ValueError("Review newly licensed component " + p["name"])
        path = root/"LICENSE-MIT"
        if not path.is_file() and p["license"]=="MIT":
            path = root/"LICENSE"
        texts = [path.read_text(encoding="utf8").strip()]
        if "Unicode" in p["license"]:
            texts.append((root/"LICENSE-UNICODE").read_text(encoding="utf8").strip())
        if any("Permission is hereby granted" not in x for x in texts):
            raise ValueError("Inspect license for " + p["name"])
        sections.append("\n\n".join([f"{p['name']}-{p['version']}  /  {p['license']}",
                                    p["repository"],*texts]))
    return header+"".join(BREAK+s+"\n\n" for s in sections)+RUST+tail


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--write",action="store_true",help="Refresh only the Cargo dependency section")
    args = parser.parse_args()
    old = NOTICES.read_text(encoding="utf8")
    current = render(old)
    if args.write:
        NOTICES.write_text(current,encoding="utf8",newline="\n")
    elif old!=current:
        raise SystemExit("Dependency notices differ. Inspect the lockfile, then run tools/notices.py --write.")
    print("Verified locked dependency notices and preserved the Rust distribution section.")


if __name__=="__main__":
    main()
