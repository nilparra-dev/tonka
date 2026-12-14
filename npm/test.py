"""Install the actual tarballs through an isolated npm registry on the native runner."""

import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
from urllib.parse import unquote


class Registry(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        path = unquote(self.path)
        if path not in self.server.routes:
            self.send_error(404)
            return
        data = self.server.routes[path]
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream" if path.endswith(".tgz") else "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def routes(directory, registry, version):
    result = {}
    for package in directory.glob("*.tgz"):
        with tarfile.open(package) as archive:
            manifest = json.load(archive.extractfile("package/package.json"))
        name = manifest["name"]
        assert manifest["version"] == version
        data = package.read_bytes()
        result[f"/{package.name}"] = data
        manifest["dist"] = {
            "tarball": f"{registry}/{package.name}",
            "integrity": "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode(),
        }
        result[f"/{name}"] = json.dumps({
            "name": name, "versions": {version: manifest},
            "dist-tags": {"next" if "-" in version else "latest": version},
        }).encode()
    assert len(result) == 14
    return result


def check(root, registry, version, revision, extra):
    env = {
        **os.environ, "npm_config_registry": registry, "npm_config_cache": str(root / "cache"),
        "npm_config_audit": "false", "npm_config_fund": "false", "npm_config_ignore_scripts": "true",
        "npm_config_update_notifier": "false",
        "BUN_CONFIG_REGISTRY": registry, "BUN_INSTALL_CACHE_DIR": str(root / "bun-cache"),
        "XDG_CACHE_HOME": str(root / "xdg-cache"),
    }

    def run(command, *args, status=0):
        result = subprocess.run([shutil.which(str(command)) or command, *args], cwd=root,
                                capture_output=True, text=True, env=env, timeout=90)
        if result.returncode != status:
            raise RuntimeError(f"{command} {args} exited {result.returncode}:\n{result.stdout}{result.stderr}")
        return result.stdout.strip() if not status else result.stderr

    package = f"@udyat/tonka@{version}"
    expected = f"tonka {version} ({revision})"
    assert run("npx", "--yes", package, "--version") == expected
    prefix = root / "global install"
    run("npm", "install", "--global", "--prefix", str(prefix), package)
    cli = prefix / ("tonka.cmd" if os.name == "nt" else "bin/tonka")
    assert run(cli, "--version") == expected
    run("git", "init", "-q")
    run(cli, "init")
    item = run(cli, "new", "Test npm arguments", "--area", "ci")
    assert "Test npm arguments" in run(cli, "show", item)
    run(cli, "--invalid-option", status=2)
    run("npm", "uninstall", "--global", "--prefix", str(prefix), "@udyat/tonka")
    assert not cli.exists() and (root / "TONKA" / item).is_file()

    (root / "package.json").write_text('{"private":true,"packageManager":"pnpm@9.15.4"}')
    run("npm", "install", package)
    scope = root / "node_modules/@udyat"
    installed = list(scope.glob("tonka-*"))
    assert len(installed) == 1, installed
    local = root / "node_modules/.bin" / ("tonka.cmd" if os.name == "nt" else "tonka")
    assert run(local, "--version") == expected
    shutil.rmtree(installed[0])
    assert "optional dependencies" in run(local, "--version", status=1)
    if extra:
        shutil.rmtree(root / "node_modules")
        assert run("pnpm", "dlx", package, "--version") == expected
        assert run("bun", "x", package, "--version") == expected
    print(f"Verified {expected} via npm on {installed[0].name}")


if __name__ == "__main__":
    directory, version, revision, *options = sys.argv[1:]
    with ThreadingHTTPServer(("127.0.0.1", 0), Registry) as server:
        registry = f"http://127.0.0.1:{server.server_port}"
        server.routes = routes(Path(directory), registry, version)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with tempfile.TemporaryDirectory() as root:
                check(Path(root), registry, version, revision, "--extra" in options)
        finally:
            server.shutdown()
