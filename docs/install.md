# Install a Tonka candidate

You need access to the repository's [CI runs](https://github.com/nilparra-dev/tonka/actions/workflows/ci.yml). There is no public download yet. For a source build, see the [README](../README.md#install).

Choose a successful run for the commit you want to test. Download `tonka-<target>` from **Artifacts** and unzip it in an empty directory. It contains a `.tar.gz` and its `.sha256` file. Run the commands below in that directory. No Rust toolchain is needed. Install Git for repository history.

| System | x64 | ARM64 |
|---|---|---|
| Windows | `x86_64-pc-windows-msvc` | `aarch64-pc-windows-msvc` |
| Linux with glibc | `x86_64-unknown-linux-gnu` | `aarch64-unknown-linux-gnu` |
| macOS | `x86_64-apple-darwin` | `aarch64-apple-darwin` |

Pull requests and pushes to `main` build Windows x64, Linux x64 and macOS ARM64. Manual runs and version tags request all six targets. [Run 49049327739](https://github.com/nilparra-dev/tonka/actions/runs/49049327739) built and installed all six at `d480249`. Check the install job for your target when using a newer archive. The checksum checks the download against that run. It does not authenticate the publisher.

## Windows PowerShell

```powershell
$ErrorActionPreference = 'Stop'
$files = @(Get-ChildItem -File tonka-*.tar.gz)
if ($files.Count -ne 1) { throw 'Expected one Tonka archive' }
$archive = $files[0].FullName
$expected = (Get-Content "$archive.sha256" -Raw).Split(' ')[0]
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
tar.exe -xzf $archive
if ($LASTEXITCODE) { throw 'Extraction failed' }
$bin = "$HOME\.local\bin"
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item .\tonka.exe $bin
$env:Path = "$bin;$env:Path"
Get-Command tonka -All
tonka --version
```

For new terminals, add `%USERPROFILE%\.local\bin` to your user `Path` in Environment Variables. Put it before other directories that contain `tonka.exe`.

## Linux and macOS

```sh
(
  set -e
  set -- tonka-*.tar.gz
  test "$#" = 1 && test -f "$1" || { echo 'Expected one Tonka archive' >&2; exit 1; }
  if command -v sha256sum >/dev/null; then
    sha256sum -c "$1.sha256"
  else
    shasum -a 256 -c "$1.sha256"
  fi
  tar -xzf "$1"
  mkdir -p "$HOME/.local/bin"
  install -m 755 tonka "$HOME/.local/bin/tonka"
)
```

After a successful install, put this directory first in your shell profile and current shell:

```sh
export PATH="$HOME/.local/bin:$PATH"
type -a tonka
tonka --version
```

## Check, update or remove

Compare the commit in `tonka --version` with the run's commit. In a project, `tonka doctor` shows the executable path. A project without `TONKA/` reports a setup issue until you choose to run `tonka init`.

Keep the previous archive for rollback. To update, close running copies of Tonka and repeat the steps in a fresh directory. To roll back, repeat them with the previous archive. [Update the optional skill](../README.md#for-coding-agents) from the same extracted directory.

To uninstall a prebuilt copy, remove only `tonka.exe` or `tonka` from your `.local/bin` directory. If you installed the skill, remove its `SKILL.md` too. A Cargo install uses `cargo uninstall tonka` instead. Leave the project's `TONKA/` directory in place.
