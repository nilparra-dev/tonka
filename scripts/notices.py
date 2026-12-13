"""Collect upstream notices for a native Tonka archive."""

import json
import subprocess
import sys
from pathlib import Path


NOTICE_PREFIXES = ("license", "licence", "copying", "copyright", "notice", "unlicense")


def dependencies(target):
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    metadata = json.loads(subprocess.check_output(command))
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}
    workspace = metadata["workspace_members"]
    pending = [next(key for key in workspace if packages[key]["name"] == "tonka")]
    seen = set()
    while pending:
        key = pending.pop()
        if key in seen:
            continue
        seen.add(key)
        for dep in nodes[key]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                pending.append(dep["pkg"])
    external = (packages[key] for key in seen.difference(workspace))
    return sorted(external, key=lambda p: (p["name"], p["version"]))


def notices(target):
    yield f"Third-party notices for Tonka ({target})"
    for package in dependencies(target):
        root = Path(package["manifest_path"]).parent
        name = f"{package['name']} {package['version']}"
        # Some crates ship additional terms, e.g. LICENSE-WHATWG and LICENSE-UNICODE.
        files = {
            p for p in root.iterdir() if p.is_file() and p.name.lower().startswith(NOTICE_PREFIXES)
        }
        if package["license_file"]:
            files.add(root / package["license_file"])
        if not files:
            raise SystemExit(f"No license files found for {name}. Review before packaging.")
        yield f"## {name} ({package['license'] or 'see license file'})"
        for path in sorted(files, key=lambda p: p.name):
            yield f"### {path.name}\n\n{path.read_text(encoding='utf-8').strip()}"


if __name__ == "__main__":
    target, output = sys.argv[1:]
    Path(output).write_bytes(("\n\n".join(notices(target)) + "\n").encode("utf-8"))
