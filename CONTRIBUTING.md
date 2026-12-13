# Contributing to Tonka

For a bug, [open an issue](https://github.com/nilparra-dev/tonka/issues/new/choose) with a small reproduction.
For a security issue, [report it privately](.github/SECURITY.md).
If a change affects the file format or CLI output, discuss it before writing a patch.

## Where to start

- [tonka-cli](crates/tonka-cli/) parses arguments, prints results and tests commands against real repositories.
- [tonka-core](crates/tonka-core/) reads task files, scans source and follows Git history. See the [design](docs/design.md) and [decisions](docs/adr/).
- [docs](docs/) contains the guides and command reference. The [website](web/) renders the same Markdown files as GitHub.
- [scripts](scripts/) packages native binaries and measures the CLI. See the [release checks](docs/release.md).

## Run locally

Use a full Git clone and Rust 1.88 or newer with Cargo, rustfmt and Clippy. On Windows with MSVC, use a shell with the C++ build tools and Windows SDK available.

Run the CLI from the checkout so you test your changes rather than another copy on `PATH`:

```sh
cargo run --locked --quiet -p tonka -- help agents
cargo run --locked --quiet -p tonka -- doctor
```

Below, `tonka` stands for `cargo run --locked --quiet -p tonka --` unless you're using a matching [installed binary](docs/install.md).

## Track the change

This repository already has `TONKA/`. Follow [AGENTS.md](AGENTS.md) and the [Tonka workflow](skills/tonka/SKILL.md).

1. Check `tonka ls` and `tonka resume <id>` before starting. For new work, run `tonka new "Short title" --area cli` with the relevant area. Use the returned ID in a branch name like `<id>-topic`. If you're contributing from a fork, push the branch there and open a PR against `main`.
2. Commit `TONKA/<id>` with any `TODO(<id>): <step>` anchors next to the code. Use `tonka edit` for changes to the item. Remove each anchor as you finish its step.
3. Once the item text is committed and no anchors remain, run `tonka done <id>`. Commit the deletion with the implementation. Until then the closure is pending.

End each related commit message with a blank line followed by a `Work:` trailer. For several IDs, use one line per ID with no blank lines between them. For example:

```text
feat(auth): validate the passkey challenge

Work: auth-7f3k
```

### Optional hook

With `tonka` on Git's `PATH`, run `tonka hook install`. The `commit-msg` hook adds the branch item's trailer through the closing commit. It doesn't block a commit if Tonka is missing or fails. Check the message before pushing.

`tonka doctor` shows the hook path, including `core.hooksPath` overrides. If another hook exists, [keep it and call Tonka from it](docs/commands.md#hook). To uninstall, remove only the hook marked `# Installed by tonka.`

### Squash merges

On the feature branch, commit all closures first. Replace `origin/main` with the actual target:

```sh
tonka review --base origin/main --trailers
```

Paste the entire output into the final trailer block of the squash message, including every `Work-Closed:` line. Keep any other relevant `Work:` lines in the same block. Check the final message in GitHub, since a local hook can't update it.

The export covers items opened and closed on the branch that would otherwise disappear. An empty result means no extra pairs are needed. Regular merges preserve the original commits. See [ADR-0009](docs/adr/0009-squash-closures.md).

## Checks

Run these from the repository root. Fetch the target branch first and replace `origin/main` if the PR targets a different branch.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo run --locked --quiet -p tonka -- lint --all-history
cargo run --locked --quiet -p tonka -- lint --changed --base origin/main
cargo run --locked --quiet -p tonka -- review --base origin/main
```

`review` reports unlinked commits but exits 0. Use `lint` for pass/fail. [CI](.github/workflows/ci.yml) also tests Rust 1.88 and runs `cargo package --workspace --locked` on Linux.

Before tagging a candidate, run the [release checks](docs/release.md). A pull request tests three native archives. A manual run also checks the other three architectures and measures performance.

For site changes, use Node 24 and run:

```sh
cd web
npm ci
npm run check
npm run build
npx playwright install chromium
npm run test:e2e
```

Include the case you tested, results and any untested platforms in the PR. For CLI changes, check the [output contract](docs/adr/0006-output-contract.md), review affected snapshots and update the [command reference](docs/commands.md) and [changelog](CHANGELOG.md) for user-visible changes.

### Website deployment

The static build uses `https://tonka.udyat.dev` for canonical and sharing URLs. Set `SITE_URL` to a different origin to test a preview. Serve the site at the domain root.

Cloudflare Workers Builds deploys the `tonka` Worker from `main`. Set the root to `web`,
`NODE_VERSION` to `24`, the build command to `npm run build` and the deploy command to
`npx wrangler deploy`. Leave branch previews off and `TONKA_PAGES` unset. Changes
under `docs/` and `brand/` also affect the build.

[Wrangler](web/wrangler.jsonc) serves only `web/dist` on `tonka.udyat.dev`. The website
is public even when the source repository is private. Import public guides explicitly
in the docs route rather than copying the entire `docs/` directory.

After building, run `npx wrangler deploy --dry-run` in `web/` to check the upload
without publishing. Run `npx wrangler dev --local` to check redirects and the custom
404 page. For a rollback, select the previous working version in the Worker's
Deployments tab and revert the change through a PR before the next deployment.

## GitHub Actions for other repositories

Save this as `.github/workflows/tonka.yml` in a project that uses Tonka. It checks the PR head against the event's base commit, even when the target isn't the default branch. Full history lets Tonka find the merge base and verify old IDs.

The install step builds from source. While `nilparra-dev/tonka` is private, change `runs-on` to a trusted runner with read access to that repository. A standard hosted runner with only the consuming repository's `GITHUB_TOKEN` can't fetch it. Don't put credentials in the workflow or expose them to untrusted PRs.

```yaml
name: Tonka
on: pull_request
permissions:
  contents: read

jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo install --locked --git https://github.com/nilparra-dev/tonka
      - uses: actions/checkout@v7
        with:
          ref: ${{ github.event.pull_request.head.sha }}
          fetch-depth: 0
          persist-credentials: false
      - env:
          BASE_SHA: ${{ github.event.pull_request.base.sha }}
        run: tonka lint --changed --base "$BASE_SHA" --format github
```

## TODO Tree

To show only Tonka anchors in VS Code's [TODO Tree](https://github.com/Gruntfuggly/todo-tree), merge these settings into your workspace `settings.json`. This replaces the extension's tag list and hides plain TODOs.

```json
{
  "todo-tree.general.tags": ["TODO", "FIXME", "HACK"],
  "todo-tree.regex.regexCaseSensitive": true,
  "todo-tree.regex.regex": "\\b($TAGS)\\([a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4}\\)"
}
```

The editor matches the ID format. Run `tonka lint` to check that each ID still names an open item.
