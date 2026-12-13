"""Measure a release binary in disposable Git projects. No timing gates here."""

import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def measure(root, binary, args, check):
    samples = []
    peaks = []
    command = [binary, *args, "--json"]
    # Keep the profiler output outside the scanned tree.
    rss = root.parent / "rss"
    if sys.platform == "linux":
        command = ["/usr/bin/time", "-f", "%M", "-o", rss, *command]
    for run in range(6):
        start = time.perf_counter()
        output = subprocess.check_output(command, cwd=root)
        elapsed = time.perf_counter() - start
        check(json.loads(output))
        if run:
            samples.append(elapsed * 1000)
            if rss.exists():
                peaks.append(int(rss.read_text()) / 1024)
    memory = f", peak {max(peaks):.1f} MiB" if peaks else ""
    print(f"  {' '.join(args)}: {statistics.median(samples):.1f} ms{memory}", flush=True)


def workflow(root, binary):
    source = root / "client.js"
    original = b"// TODO: retry\n"
    source.write_bytes(original)
    for i in range(9999):
        (root / f"file-{i}.js").write_bytes(b"export const value = 42;\n")
    subprocess.run(["git", "add", "."], cwd=root, check=True)
    subprocess.run(["git", "commit", "-qm", "Base"], cwd=root, check=True)
    item_id = "net-0000"
    before = f"// TODO({item_id}): test\n".encode() + original
    source.write_bytes(before)

    def check_show(report):
        assert report["id"] == item_id and report["status"] == "open"
        assert len(report["anchors"]) == 1

    def check_near(report):
        assert [item["id"] for item in report["matches"]] == [item_id]

    def check_lint(report):
        assert report["problems"] == []

    def check_review(report):
        assert report["items"][0]["id"] == item_id
        assert len(report["items"][0]["anchors"]["added"]) == 1

    def check_preview(report):
        [item] = report["items"]
        assert not report["write"] and item["title"] == "retry" and item["line"] == 2
        assert not (root / "TONKA" / item["id"]).exists() and source.read_bytes() == before

    def check_write(report):
        [item] = report["items"]
        assert report["write"] and item["title"] == "retry" and item["line"] == 2
        path = root / "TONKA" / item["id"]
        assert path.is_file() and item["id"] in source.read_text()
        # Restore only this sample's generated files, outside the timer.
        path.unlink()
        source.write_bytes(before)

    print("10,000 source files, one changed")
    measure(root, binary, ["show", item_id], check_show)
    measure(root, binary, ["lint", "--changed", "--base", "HEAD"], check_lint)
    measure(root, binary, ["resume", item_id], check_show)
    measure(root, binary, ["near", "client.js:1"], check_near)
    measure(root, binary, ["review", "--base", "HEAD"], check_review)
    measure(root, binary, ["adopt", "client.js"], check_preview)
    measure(root, binary, ["adopt"], check_preview)
    measure(root, binary, ["adopt", "--write"], check_write)


def stress(root, binary):
    def check_empty(report):
        assert report["items"] == [] and report["files"] == []

    print("32 MiB of UTF-8 without markers")
    large = root / "large.js"
    large.write_bytes((b" " * 1023 + b"\n") * 32768)
    measure(root, binary, ["adopt"], check_empty)
    large.unlink()

    print("2,000 binaries of 32 KiB")
    for i in range(2000):
        (root / f"{i}.bin").write_bytes(bytes(32768))
    measure(root, binary, ["adopt"], check_empty)


def many_items(root, binary):
    def check_count(report):
        assert report["items"] == [] and report["totals"]["items"] == 5000

    for i in range(1, 5000):
        (root / "TONKA" / f"net-{i:04}").write_bytes(f"net-{i:04}  Example\n".encode())
    print("5,000 open items")
    measure(root, binary, ["ls", "--limit", "0"], check_count)


def main(binary):
    for key in list(os.environ):
        if key.startswith("GIT_"):
            del os.environ[key]
    os.environ.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
    for role in ("AUTHOR", "COMMITTER"):
        os.environ[f"GIT_{role}_NAME"] = "Bench"
        os.environ[f"GIT_{role}_EMAIL"] = "bench@example.com"
    print(platform.platform(), platform.machine(), os.cpu_count(), "logical CPUs")
    subprocess.run(["git", "--version"], check=True)
    subprocess.run([binary, "--version"], check=True)
    print("Median of five warm CLI runs including startup and JSON output")
    for scenario in (workflow, stress, many_items):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "project"
            subprocess.run(["git", "init", "-qb", "main", root], check=True)
            subprocess.run([binary, "init"], cwd=root, check=True, stdout=subprocess.DEVNULL)
            (root / "TONKA" / "net-0000").write_bytes(b"net-0000  Test\n")
            scenario(root, binary)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
