"""Repackage the six verified GitHub release archives for npm without rebuilding Rust."""

import gzip
import hashlib
import io
import json
from pathlib import Path
import re
import sys
import tarfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
NAME = "@udyat/tonka"
TARGETS = {
    "linux-x64-gnu": "x86_64-unknown-linux-gnu",
    "linux-arm64-gnu": "aarch64-unknown-linux-gnu",
    "darwin-x64": "x86_64-apple-darwin",
    "darwin-arm64": "aarch64-apple-darwin",
    "win32-x64": "x86_64-pc-windows-msvc",
    "win32-arm64": "aarch64-pc-windows-msvc",
}


def pack(output, manifest, files):
    filename = manifest["name"].split("/")[1] + ".tgz"
    files["package.json"] = (json.dumps(manifest, indent=2) + "\n").encode()
    # Keep executable modes even when preparing the tarballs on Windows.
    with (output / filename).open("wb") as stream, gzip.GzipFile(
        filename="", fileobj=stream, mode="wb", mtime=0, compresslevel=9
    ) as compressed, tarfile.open(fileobj=compressed, mode="w") as archive:
        for name, data in files.items():
            info = tarfile.TarInfo(f"package/{name}")
            info.mode = 0o755 if name in ("tonka", "tonka.exe", "tonka.cjs") else 0o644
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))
    print(f'{manifest["name"]}@{manifest["version"]} -> {filename}')


def native_files(source, binary):
    expected = Path(f"{source}.sha256").read_text().split()[0]
    if hashlib.sha256(source.read_bytes()).hexdigest() != expected:
        raise ValueError(f"Checksum mismatch: {source}")
    files = {}
    with tarfile.open(source, "r:gz") as archive:
        for name in (binary, "LICENSE", "THIRD-PARTY-NOTICES.txt", "skills/tonka/SKILL.md"):
            member = archive.getmember(name)
            if not member.isfile() or not member.size:
                raise ValueError(f"Invalid {name} in {source}")
            files[name] = archive.extractfile(member).read()
    return files


def main(version, source, output):
    if not re.fullmatch(r"\d+\.\d+\.\d+(-rc\.\d+)?", version):
        raise ValueError(f"Invalid release version: {version}")
    output.mkdir(parents=True, exist_ok=False)
    common = {
        "version": version,
        "license": "MIT",
        "homepage": "https://tonka.udyat.dev",
        "repository": {"type": "git", "url": "git+https://github.com/nilparra-dev/tonka.git"},
        "bugs": {"url": "https://github.com/nilparra-dev/tonka/issues"},
        "publishConfig": {"access": "public"},
    }
    dependencies = {}
    for platform, target in TARGETS.items():
        os_name, cpu = platform.split("-")[:2]
        name = f"{NAME}-{platform}"
        dependencies[name] = version
        manifest = {
            **common, "name": name, "os": [os_name], "cpu": [cpu],
            "description": f"Tonka native binary for {platform}. Install {NAME} instead.",
        }
        if os_name == "linux":
            manifest["libc"] = ["glibc"]
        binary = "tonka.exe" if os_name == "win32" else "tonka"
        files = native_files(source / f"tonka-{version}-{target}.tar.gz", binary)
        files["README.md"] = f"Install `npm install -g {NAME}@{version}` for the Tonka CLI.\n".encode()
        pack(output, manifest, files)

    manifest = {
        **common, "name": NAME, "description": "Track work with TODOs and Git.",
        "keywords": ["git", "todo", "cli", "coding-agents", "task-management"],
        "bin": {"tonka": "tonka.cjs"}, "engines": {"node": ">=22"},
        "optionalDependencies": dependencies,
    }
    pack(output, manifest, {
        "LICENSE": (ROOT / "LICENSE").read_bytes(),
        "README.md": (HERE / "README.md").read_text(encoding="utf-8").replace("@VERSION", f"@{version}").encode(),
        "tonka.cjs": (HERE / "tonka.cjs").read_text(encoding="utf-8").encode(),
    })


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("Usage: python npm/pack.py VERSION ARCHIVE_DIR OUTPUT_DIR")
    main(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
