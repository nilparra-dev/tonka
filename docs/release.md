# Check a release candidate

Run the [CI workflow](../.github/workflows/ci.yml) manually on the candidate branch **before tagging**. Leave `draft_release` off. Record the full commit ID, version and run URL in the PR. A manual run builds artifacts for testing. It does not publish packages or deploy the website. If the commit changes, repeat the checks on the new commit.

## Check the archives

1. Check the Rust, MSRV, web, package and performance results. Confirm that all six native builds and all six install jobs passed for the same revision. The target names and extraction commands are in [installation](install.md).
2. Each install job checks the archive checksum, license, third-party notices, agent skill and `tonka --version`. It replaces the installed copy with the same build, then removes the executable and checks that project data remains.
3. The unpacked binary also creates and closes a task on a feature branch. The job merges that branch normally and squashes it separately with `review --trailers`. A fresh single-branch clone of each result must recover the title with `show`, `resume` and `why`. A commit that reintroduces the closed anchor must fail `lint --changed` with exit code 1 and the correct line.
4. Test an actual version change separately. In an isolated directory, create and commit an item and an anchor with the previous binary. Replace it with the candidate. Check `show`, `lint` and `git status --porcelain`, then create and commit a second item. Restore the previous binary, verify both titles and the original anchor, and reinstall the candidate. Record both revisions. A development build is not a previous public release.

## Check dependency notices

Each crate includes a copy of the root `LICENSE`. Keep all three copies identical.
Native archives also include `THIRD-PARTY-NOTICES.txt`. The [packaging script](../scripts/package.sh)
uses Python 3 to collect license and notice files from the target's Cargo dependencies,
including build dependencies. When changing dependencies, check the generated notices
against the upstream packages for additional terms or files outside the crate root.

## Reproduce the measurements

Use a release build on an idle machine. Record the CPU, RAM, OS, Git and Rust versions. Keep the [file budgets](design.md#performance-budget) separate from end-to-end CLI times. Do not compare a cold run to a warm median.

```sh
git rev-parse HEAD
git --version
rustc -Vv
cargo run --locked --release -p tonka-core --example perf -- --files 10000
cargo run --locked --release -p tonka-core --example perf -- --files 100000
cargo run --locked --release -p tonka-core --example history -- --items 2500
cargo run --locked --release -p tonka-core --example history -- --items 2500 --commits 50000
cargo run --locked --release -p tonka-core --example history -- --items 2500 --commits 100000
cargo build --locked --release -p tonka
python3 scripts/measure-cli.py target/release/tonka
```

On Windows use `python` and `target/release/tonka.exe`. Run the same script with the previous binary for comparison. The script creates temporary Git repositories and checks results after each command. It reports the median of five warm runs, including startup and JSON output. On Linux it uses GNU `/usr/bin/time` to report the largest peak RSS of those runs, not the sum of concurrent processes.

- The file benchmark checks one anchor per 1,000 files and changes a single file for lint. If it misses a budget, compare the diff and scan stages before changing either path.
- The history benchmark holds the number of closed items at 2,500 and adds unrelated commits. It loads the tree once. The oldest title must survive beyond the 5,000-commit trailer window, and `show --all-history` must recover both original commits. Git log output and parsed results can grow with the requested history. An output limit does not bound those reads.
- The CLI benchmark compares `adopt client.js` with `adopt` on the same 10,000 files. Both scan the whole workspace for IDs and read item history. The second pass reads and decodes the requested files, so their difference estimates the extra cost of widening the scope. It does not isolate disk I/O. Write samples restore the original fixture outside the timer.
- Memory cases use a 32 MiB text file, 2,000 binary files and 5,000 open items. `adopt` reads a whole file before deciding whether to skip it and retains original and replacement data for planned writes. `ls --limit 0` still loads the items to count them.

## Windows baseline for 0.1.0-rc.1

The benchmarks used the core sources at `0d7f12c` on Windows 10 build 19045, Core i5-11400H, 12 logical CPUs, 15.7 GiB RAM, Git 2.43.0.windows.1 and Rust 1.99.1. These release-build numbers are warm medians, not cold-start guarantees.

| Source files | `show` | `lint --changed` | Windows budgets |
|---:|---:|---:|---:|
| 10,000 | 130.5 ms | 359.3 ms | 450 / 450 ms |
| 100,000 | 784.7 ms | 1.1 s | 3 / 1.5 s |

At 100,000 files the diff took 769 ms and scanning took 278 ms. Both lint medians need the Windows allowance. A scan cache would not address the larger cost.

| Commits | Open item | Oldest closed item | Oldest with `--all-history` | `ls --done` | `why` |
|---:|---:|---:|---:|---:|---:|
| 5,002 | 110 ms | 189 ms | 164 ms | 293 ms | 264 ms |
| 50,000 | 96 ms | 516 ms | 988 ms | 744 ms | 729 ms |
| 100,000 | 99 ms | 766 ms | 1.7 s | 1.0 s | 1.1 s |

The separate CLI comparison used 10,000 small files with one change and an explicit `HEAD` base. Both builds have identical core sources. The runs were sequential, so differences also reflect system load and cache state.

| CLI command | Previous development build `b456273` | Candidate `0d7f12c` |
|---|---:|---:|
| `show` | 319 ms | 240 ms |
| `lint --changed` | 299 ms | 285 ms |
| `resume` | 211 ms | 234 ms |
| `near` | 236 ms | 254 ms |
| `review` | 448 ms | 421 ms |
| `adopt client.js` | 243 ms | 255 ms |
| `adopt` | 636 ms | 655 ms |
| `adopt --write` | 623 ms | 640 ms |

The candidate took about 400 ms longer to preview all files than to preview one. Narrow the target when possible. Skipping the initial scan would risk reusing an ID outside that target.

## Before making anything public

Check the repository and documentation links without an authenticated session. Confirm the name, registry ownership, public access and [changelog](../CHANGELOG.md). Keep optional search, hook management, staged lint and package-manager integrations out of the announced feature set until tested.

Review the repository history and past PRs before changing visibility. In GitHub settings, use [the repository card](../brand/artwork/github.png) as the social preview. Check the website and the private reporting link in the [security policy](../.github/SECURITY.md) before announcing either one.

## Prepare a draft

Only after approval, tag the verified commit with `v` followed by its exact Cargo version.
A tag push runs CI without creating a release. To prepare a draft, run `ci.yml` manually **on that tag** with `draft_release` enabled. For example, for an existing `v0.1.0-rc.1` tag:

```sh
gh workflow run ci.yml --ref v0.1.0-rc.1 -f draft_release=true
```

The [draft job](../.github/workflows/release.yml) waits for the full matrix and uses only archives from that run.
It attaches six `.tar.gz` archives, two Windows ZIPs and their eight SHA-256 files.
The [WinGet script](../scripts/winget.py) checks that the Windows archives contain identical files.
The draft job marks prerelease versions accordingly.
Review the generated notes against the changelog and verify the tag, checksums and download links before publishing manually.
The workflow does not publish the draft or upload crates.

Publish `tonka-core` before `tonka`, since the CLI requires that exact version. Repeat installation and the [quickstart](quickstart.md) from each public channel before advertising it. Website activation is a [separate decision](../CONTRIBUTING.md#website-deployment).

## Direct installers and Scoop

After publication, update `release` and the four `.tar.gz` digests in [install.sh](../web/public/install.sh)
and the version and two ZIP digests in [install.ps1](../web/public/install.ps1).
Set `VERSION` in the [installer tests](../.github/workflows/installers.yml) to the same version.
Check all six runners before merging. After deployment, compare both scripts on `tonka.udyat.dev`
with the files in `web/public/`.

Run `checkver.ps1` in the [Scoop bucket](https://github.com/nilparra-dev/scoop-bucket#updating-the-manifest).
Compare both hashes with the published ZIPs and check the x64 and ARM64 install jobs.

## Homebrew and WinGet

Update the version and four SHA-256 values in the [tap formula](https://github.com/nilparra-dev/homebrew-tap/blob/main/Formula/tonka.rb).
Check that the tap tests install, run and remove the new binary on both architectures on macOS and Linux.

After publication, the [WinGet workflow](../.github/workflows/winget.yml) downloads the
Windows archives and checksums from the release. Both Windows runners must pass
`winget validate`, install the portable command, report the tagged commit and uninstall it.
Download the `winget-manifests` artifact into `manifests/` in a fork of
[winget-pkgs](https://github.com/microsoft/winget-pkgs). Submit only the three files for
the new version under `manifests/u/UDYAT/Tonka/`. Check the PR for validation and CLA requests.

To reproduce the manifest set locally with Python 3.11+:

```sh
gh release download v0.1.0-rc.1 --dir target/winget --pattern '*-pc-windows-msvc.*'
python scripts/winget.py 0.1.0-rc.1 target/winget
winget validate --manifest target/winget/manifests/u/UDYAT/Tonka/0.1.0-rc.1
```

## Publish to npm

The [npm workflow](../.github/workflows/npm.yml) runs when a GitHub release is published.
It checks the SHA-256 files, packs the six native packages and `@udyat/tonka`, and tests
the same tarballs through a local registry on all six runners. Each install must report
the version and source commit of the release tag. Only the publish job has OIDC access.
Release candidates use `next`. Stable versions use `latest`.

For a rehearsal, run the workflow on `main` with the published tag and leave `publish` off.
PRs that change npm packaging use the first public candidate as a fixture. To test locally
with Python 3.11+, Node 24, Git and the GitHub CLI, start with empty output directories:

```sh
gh release download v0.1.0-rc.1 --dir target/npm-rc1 --pattern 'tonka-*.tar.gz*'
python npm/pack.py 0.1.0-rc.1 target/npm-rc1 target/npm-packages
python npm/test.py target/npm-packages 0.1.0-rc.1 "$(git rev-parse 'v0.1.0-rc.1^{commit}')"
python npm/publish.py target/npm-packages 0.1.0-rc.1 --dry-run
```

Add `--extra` to the test command to exercise `pnpm dlx` and `bun x` if both are installed.
Keep the output directory outside the package sources. Use a fresh directory for each build.

### First publication

npm requires existing packages before it can trust a workflow. Download the `npm-packages`
artifact from a successful six-platform run. From a signed-in npm account with write access
to `@udyat` and 2FA enabled, run `python npm/publish.py DIRECTORY VERSION --publish`.
It publishes the native packages first and the launcher last. If interrupted, rerun with
the same artifact. It skips versions with matching integrity and stops on a mismatch.

Before the next release, configure [trusted publishing](https://docs.npmjs.com/trusted-publishers/)
for each of the seven packages. Use `nilparra-dev/tonka`, workflow `npm.yml`, and allow
`npm publish`. Configure it within two days of the first automated publish so the setup
doesn't expire. To retry a failed release, dispatch the workflow on `main` with the original
tag and `publish` enabled. Verify `npx --yes @udyat/tonka@VERSION --version` outside the checkout.
