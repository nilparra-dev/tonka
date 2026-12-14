"""Publish the tested tarballs, leaving the CLI until all six binaries are available."""

import base64
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
from urllib.error import HTTPError
from urllib.request import urlopen

from pack import NAME, TARGETS


def published(name, version, path):
    try:
        with urlopen(f"https://registry.npmjs.org/{name.replace('/', '%2f')}/{version}", timeout=30) as response:
            integrity = json.load(response)["dist"]["integrity"]
    except HTTPError as error:
        if error.code == 404:
            return False
        raise
    expected = "sha512-" + base64.b64encode(hashlib.sha512(path.read_bytes()).digest()).decode()
    if integrity != expected:
        raise ValueError(f"{name}@{version} already exists with different contents")
    return True


def publish(directory, version, dry_run):
    tag = "next" if "-" in version else "latest"
    npm = shutil.which("npm")
    if not npm:
        sys.exit("npm is required")
    pending = []
    for name in [*(f"{NAME}-{target}" for target in TARGETS), NAME]:
        path = directory / (name.split("/")[1] + ".tgz")
        with tarfile.open(path) as archive:
            manifest = json.load(archive.extractfile("package/package.json"))
        if manifest["name"] != name or manifest["version"] != version:
            raise ValueError(f"Expected {name}@{version} in {path}")
        if not dry_run and published(name, version, path):
            print(f"Already published: {name}@{version}")
        else:
            pending.append(path)
    for path in pending:
        command = [npm, "publish", str(path.resolve()), "--access", "public", "--tag", tag,
                   "--ignore-scripts", "--registry=https://registry.npmjs.org/"]
        if dry_run:
            command.append("--dry-run")
        subprocess.run(command, check=True)


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.argv[3] not in ("--dry-run", "--publish"):
        sys.exit("Usage: python npm/publish.py PACKAGE_DIR VERSION [--dry-run | --publish]")
    publish(Path(sys.argv[1]), sys.argv[2], sys.argv[3] == "--dry-run")
