#!/bin/sh
# Keep the entire install in one subshell so a truncated pipe cannot run half of it.
(
    set -eu
    fail() { printf 'tonka: %s\n' "$*" >&2; exit 1; }
    release=0.1.0-rc.1
    version=${TONKA_VERSION:-$release}
    dir=${TONKA_INSTALL_DIR:-"$HOME/.local/bin"}
    case "$dir" in /*) ;; *) fail "TONKA_INSTALL_DIR must be an absolute path" ;; esac
    case "$version" in *[!0-9.rc-]*) fail "Invalid version: $version" ;; esac
    printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$' ||
        fail "Expected a version like $release"

    case "$(uname -s)" in
        Darwin) os=apple-darwin ;;
        Linux)
            os=unknown-linux-gnu
            getconf GNU_LIBC_VERSION >/dev/null 2>&1 || fail "Linux builds require glibc"
            ;;
        *) fail "Supported systems: macOS and Linux with glibc" ;;
    esac
    case "$(uname -m)" in
        x86_64|amd64) cpu=x86_64 ;;
        aarch64|arm64) cpu=aarch64 ;;
        *) fail "Supported architectures: x64 and ARM64" ;;
    esac
    target=$cpu-$os
    case "$target" in
        x86_64-apple-darwin) expected=41da81334a0ead6fe59b05b53e17ef8a981fc465893ee61f17f00ed4e9015201 ;;
        aarch64-apple-darwin) expected=25f2aeb5634c56ad623b4ee16330bd4cf5193ac4989d276c9d2e678e1e0cfc24 ;;
        x86_64-unknown-linux-gnu) expected=2e31dc7c75eb10bcf079e3bd8f8e58cf366fec918fc2bc84347115d05995456f ;;
        aarch64-unknown-linux-gnu) expected=d2a8d97a37b13fbfb78081cb5006eb3946d8b7cd8d87526c5b13fd2f6008a510 ;;
    esac

    mkdir -p "$dir"
    bin=$dir/tonka
    if [ -L "$bin" ] || { [ -e "$bin" ] && [ ! -f "$bin" ]; }; then
        fail "Refusing to replace a link or non-file: $bin"
    fi
    tmp=$(mktemp -d "$dir/.tonka.XXXXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' HUP INT TERM
    url="https://github.com/nilparra-dev/tonka/releases/download/v$version/tonka-$version-$target.tar.gz"
    download() { curl --proto '=https' --retry 2 -fsSL "$1" -o "$2"; }
    if [ "$version" != "$release" ]; then
        download "$url.sha256" "$tmp/checksum"
        read -r expected _ < "$tmp/checksum"
    fi
    download "$url" "$tmp/archive.tar.gz"
    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum < "$tmp/archive.tar.gz")
    else
        actual=$(shasum -a 256 < "$tmp/archive.tar.gz")
    fi
    [ "${actual%% *}" = "$expected" ] || fail "SHA-256 mismatch for $target"
    tar -xzf "$tmp/archive.tar.gz" -C "$tmp" tonka
    chmod 755 "$tmp/tonka"
    [ "$("$tmp/tonka" -V)" = "tonka $version" ] || fail "Unexpected binary version"
    mv -f "$tmp/tonka" "$bin"
    printf 'Installed tonka %s at %s\n' "$version" "$bin"
    if [ "$(command -v tonka || :)" != "$bin" ]; then
        printf 'Put %s first on your PATH, then run tonka --version.\n' "$dir"
    fi
)
