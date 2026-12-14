# Install Tonka

Install Git for history lookups. Choose a direct installer or use [npm](#npm),
[Homebrew](#homebrew) or [Scoop](#scoop). You can also [download an archive](#prebuilt-candidates)
or [build from source](#from-source).

## Direct installers

On macOS or Linux with glibc, run:

```sh
curl -fsSL https://tonka.udyat.dev/install.sh | sh
```

The script installs `~/.local/bin/tonka`. If your shell can't find it, run
`export PATH="$HOME/.local/bin:$PATH"` and add that line to your shell profile.

On Windows, run this in PowerShell:

```powershell
irm https://tonka.udyat.dev/install.ps1 | iex
```

PowerShell installs `$HOME\.local\bin\tonka.exe` and adds the directory to your
current session and user `Path`. Run `tonka --version` to check the installation.

Both [install.sh](https://tonka.udyat.dev/install.sh) and [install.ps1](https://tonka.udyat.dev/install.ps1)
select the x64 or ARM64 archive and check its SHA-256 and CLI version before replacing
the executable. They install only the CLI. Set `TONKA_INSTALL_DIR` to an absolute
directory to choose a different location and manage `PATH` yourself.
Set `TONKA_VERSION` to a published version without the `v` prefix to pin a release.

## npm

With Node.js 22 or newer, try [@udyat/tonka](https://www.npmjs.com/package/@udyat/tonka)
without installing it globally:

```sh
npx @udyat/tonka --help
```

To use `tonka` in any repository:

```sh
npm install -g @udyat/tonka
tonka --version
```

npm installs one native binary for Windows, macOS or Linux with glibc on x64 or ARM64.
Leave optional dependencies enabled. The unscoped `tonka` package on npm is a different project.
To pin this candidate, use `npm install -g @udyat/tonka@0.1.0-rc.1`.

## Homebrew

On macOS or Linux with glibc, install the x64 or ARM64 binary from
[our tap](https://github.com/nilparra-dev/homebrew-tap):

```sh
brew install nilparra-dev/tap/tonka
tonka --version
```

The optional agent skill is at `$(brew --prefix tonka)/share/tonka/skills/tonka/SKILL.md`.

## Scoop

On Windows x64 or ARM64 with [Scoop](https://scoop.sh/), add the
[UDYAT bucket](https://github.com/nilparra-dev/scoop-bucket) once:

```powershell
scoop bucket add udyat https://github.com/nilparra-dev/scoop-bucket
scoop install udyat/tonka
tonka --version
```

The optional agent skill is at `$(scoop prefix tonka)\skills\tonka\SKILL.md`.

## From source

Use Rust 1.88 or newer to install from [crates.io](https://crates.io/crates/tonka/0.1.0-rc.1). Cargo needs an explicit version for a release candidate.

```sh
cargo install --locked tonka --version 0.1.0-rc.1
```

To build the same version from its Git tag:

```sh
cargo install --locked --git https://github.com/nilparra-dev/tonka --tag v0.1.0-rc.1
```

To build the version in a local checkout instead, run this from its root:

```sh
cargo install --locked --path crates/tonka-cli
```

Check `tonka --version`, then try the [quickstart](quickstart.md).

## Prebuilt candidates

Download the archive and checksum for your system from [Tonka 0.1.0-rc.1](https://github.com/nilparra-dev/tonka/releases/tag/v0.1.0-rc.1). Save both files in the same empty directory. Run the commands for your system there.

| System | x64 | ARM64 |
|---|---|---|
| [Windows](#windows-powershell) | [Archive][win-x64] · [SHA-256][win-x64-sha] | [Archive][win-arm] · [SHA-256][win-arm-sha] |
| [Linux with glibc](#linux-and-macos) | [Archive][linux-x64] · [SHA-256][linux-x64-sha] | [Archive][linux-arm] · [SHA-256][linux-arm-sha] |
| [macOS](#linux-and-macos) | [Intel][mac-x64] · [SHA-256][mac-x64-sha] | [Apple silicon][mac-arm] · [SHA-256][mac-arm-sha] |

[win-x64]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-pc-windows-msvc.tar.gz
[win-x64-sha]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-pc-windows-msvc.tar.gz.sha256
[win-arm]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-pc-windows-msvc.tar.gz
[win-arm-sha]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-pc-windows-msvc.tar.gz.sha256
[linux-x64]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz
[linux-x64-sha]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz.sha256
[linux-arm]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-unknown-linux-gnu.tar.gz
[linux-arm-sha]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-unknown-linux-gnu.tar.gz.sha256
[mac-x64]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-apple-darwin.tar.gz
[mac-x64-sha]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-apple-darwin.tar.gz.sha256
[mac-arm]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-apple-darwin.tar.gz
[mac-arm-sha]: https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-apple-darwin.tar.gz.sha256

The checksum detects a damaged download. It does not authenticate the publisher.

## Windows PowerShell

For manual extraction in File Explorer, download the ZIP for
[x64](https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-x86_64-pc-windows-msvc.zip)
or [ARM64](https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1-aarch64-pc-windows-msvc.zip).
The following commands use the `.tar.gz` archive and checksum from the table above.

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

## Check the installation

`tonka -V` prints the package version. `tonka --version` also shows the source commit when available. Compare it with `cargo run --locked -p tonka -- --version` in a checkout. `tonka doctor` identifies the executable and the repository. In JSON, `revision` is the build commit, not the current repository's `HEAD`. It is `null` when the source has no revision information.

```text
$ tonka doctor
binary: /usr/local/bin/tonka
version: 0.1.0-rc.1
root: /src/app
git: git version 2.43.0
repository: true
shallow: false
format: 2
commit-msg: missing (/src/app/.git/hooks/commit-msg)
$ tonka doctor --json
{"schema":1,"binary":"/usr/local/bin/tonka","version":"0.1.0-rc.1","revision":null,"root":"/src/app","git":{"version":"git version 2.43.0","repository":true},"shallow":false,"format":"2","hook":{"path":"/src/app/.git/hooks/commit-msg","status":"missing"},"issues":[]}
```

`doctor` only reads the setup. It exits 0 when the checks pass and 1 when it finds problems, including missing Git, a shallow clone or a bad format header. Each issue includes a fix. Outside a Git repository, `shallow` and the hook path are `null`. Exit 2 means the check itself failed.

The hook is optional. Its status is `missing`, `tonka`, `foreign`, `disabled` or `unavailable`. The path follows Git's `core.hooksPath` and linked worktrees.

## For coding agents

`tonka init` adds the work-tracking section to `AGENTS.md`. `tonka help agents` prints a short guide. OpenCode can load the [full workflow](../skills/tonka/SKILL.md) when the repository has a `TONKA/` directory. To install or update the skill, run the commands for your system from the extracted archive or the matching checkout. Back up any local edits to `SKILL.md` first.

macOS and Linux:

```sh
mkdir -p ~/.config/opencode/skills/tonka
cp skills/tonka/SKILL.md ~/.config/opencode/skills/tonka/
```

Windows PowerShell:

```powershell
New-Item -ItemType Directory -Force "$HOME\.config\opencode\skills\tonka" | Out-Null
Copy-Item skills\tonka\SKILL.md "$HOME\.config\opencode\skills\tonka\"
```

## Update or remove

Compare the commit in `tonka --version` with the release tag. In a project, `tonka doctor` shows the executable path. A project without `TONKA/` reports a setup issue until you choose to run `tonka init`.

For a global npm install, run `npm install -g @udyat/tonka@latest` to update or
`npm uninstall -g @udyat/tonka` to remove it. Neither command changes tracked tasks.

With Homebrew, use `brew upgrade nilparra-dev/tap/tonka` or `brew uninstall nilparra-dev/tap/tonka`.

With Scoop, use `scoop update tonka` or `scoop uninstall tonka`.

For a direct install, rerun the installer to update or delete the executable to remove it.
If you set `TONKA_VERSION`, clear it first to get the default release.

Keep the previous archive for rollback. To update, close running copies of Tonka and repeat the steps in a fresh directory. To roll back, repeat them with the previous archive. [Update the optional skill](#for-coding-agents) from the same extracted directory.

To uninstall a prebuilt copy, remove only `tonka.exe` or `tonka` from your `.local/bin` directory. If you installed the skill, remove its `SKILL.md` too. A Cargo install uses `cargo uninstall tonka` instead. Leave the project's `TONKA/` directory in place.
