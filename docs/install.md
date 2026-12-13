# Install Tonka

The first release candidate is in testing. You can build it with Cargo or download an archive from CI. Both options need read access to the repository.

## From source

With Git and Rust 1.88 or newer:

```sh
cargo install --locked --git https://github.com/nilparra-dev/tonka
```

To build the version in a local checkout instead, run this from its root:

```sh
cargo install --locked --path crates/tonka-cli
```

Check `tonka --version`, then try the [quickstart](quickstart.md).

## Prebuilt candidates

Open the repository's [CI runs](https://github.com/nilparra-dev/tonka/actions/workflows/ci.yml). These are test builds, not public releases.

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

Compare the commit in `tonka --version` with the run's commit. In a project, `tonka doctor` shows the executable path. A project without `TONKA/` reports a setup issue until you choose to run `tonka init`.

Keep the previous archive for rollback. To update, close running copies of Tonka and repeat the steps in a fresh directory. To roll back, repeat them with the previous archive. [Update the optional skill](#for-coding-agents) from the same extracted directory.

To uninstall a prebuilt copy, remove only `tonka.exe` or `tonka` from your `.local/bin` directory. If you installed the skill, remove its `SKILL.md` too. A Cargo install uses `cargo uninstall tonka` instead. Leave the project's `TONKA/` directory in place.
