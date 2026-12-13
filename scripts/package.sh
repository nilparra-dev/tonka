#!/usr/bin/env bash
set -euo pipefail

target=${1:?pass the native Rust target triple}
package=$(cargo pkgid --locked -p tonka)
version=${package##*@}
if [[ -n "${2:-}" && "$2" != "v$version" ]]; then
  echo "Tag $2 does not match Cargo version v$version" >&2
  exit 1
fi

binary=tonka
if [[ "$target" == *-windows-msvc ]]; then
  # A clean Windows installation may not have the Visual C++ redistributable.
  export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static"
  binary=tonka.exe
fi
cargo build --locked --release --target "$target" -p tonka
build="target/$target/release"
revision=$(git rev-parse HEAD)
if [[ "$("$build/$binary" --version)" != "tonka $version ($revision)" ]]; then
  echo "Expected tonka $version built from $revision" >&2
  exit 1
fi

archive="tonka-$version-$target.tar.gz"
mkdir -p target/dist
python=python3
if [[ "${OS:-}" == Windows_NT ]]; then python=python; fi
"$python" scripts/notices.py "$target" "$build/THIRD-PARTY-NOTICES.txt"
tar -czf "target/dist/$archive" LICENSE skills/tonka/SKILL.md -C "$build" "$binary" THIRD-PARTY-NOTICES.txt
cd target/dist
if command -v sha256sum >/dev/null; then
  sha256sum "$archive" > "$archive.sha256"
else
  shasum -a 256 "$archive" > "$archive.sha256"
fi
cat "$archive.sha256"
