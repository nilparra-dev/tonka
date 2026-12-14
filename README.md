<p align="center">
  <a href="docs/quickstart.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="brand/logo/tonka-light.svg">
      <img src="brand/logo/tonka.svg" width="252" alt="tonka">
    </picture>
  </a>
</p>
<p align="center">Track work with TODOs and Git.</p>
<p align="center">
  <a href="#install">Install</a> &middot;
  <a href="docs/quickstart.md">Quickstart</a> &middot;
  <a href="docs/commands.md">Commands</a> &middot;
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <a href="docs/quickstart.md">
    <img src="web/public/quickstart.gif" width="720" alt="A developer commits a TODO, replaces it with a retry limit and uses tonka why to find the original task.">
  </a>
</p>

## Why was this line written?

You delete a TODO when you finish the work. Six months later, the code is still there.
Tonka can tell you which task the change belonged to.

```console
$ tonka why crates/tonka-core/src/adopt.rs:556
cli-y49w  Add tonka adopt for plain TODOs  (done)  a9f8871 feat(cli): add adopt command
```

That's a real [line in Tonka](https://github.com/nilparra-dev/tonka/blob/70963c67dc4c6359635d4849c708b8fe909c6b87/crates/tonka-core/src/adopt.rs#L556).
The task file is gone. Git still has the [change](https://github.com/nilparra-dev/tonka/commit/a9f8871) and the [commit that closed it](https://github.com/nilparra-dev/tonka/commit/97fb8d1).

## Install

Try [Tonka on npm](https://www.npmjs.com/package/@udyat/tonka) with Node.js 22 or newer:

```sh
npx @udyat/tonka --help
```

To keep the `tonka` command on your PATH:

```sh
npm install -g @udyat/tonka
```

With [Homebrew](https://github.com/nilparra-dev/homebrew-tap) on macOS or Linux:

```sh
brew install nilparra-dev/tap/tonka
```

Without a package manager, use the [direct installers](docs/install.md#direct-installers).
On macOS or Linux with glibc:

```sh
curl -fsSL https://tonka.udyat.dev/install.sh | sh
```

On Windows, run this in PowerShell:

```powershell
irm https://tonka.udyat.dev/install.ps1 | iex
```

You can also use [Scoop](docs/install.md#scoop) or [download Tonka 0.1.0-rc.1](docs/install.md#prebuilt-candidates).
You need Git to trace changes.

To install from [crates.io](https://crates.io/crates/tonka/0.1.0-rc.1) with Rust 1.88 or newer:

```sh
cargo install --locked tonka --version 0.1.0-rc.1
```

Check `tonka --version`, then follow the [quickstart](https://tonka.udyat.dev/docs/).

## Try it on Tonka

In a full clone of this repository, run `npx @udyat/tonka show cli-y49w` or use the installed CLI.
These commands only read files and Git history.

```sh
tonka show cli-y49w
tonka near crates/tonka-core/src/adopt.rs --limit 3
tonka ls --done --limit 5
```

`show` finds the original task and its commits. `near` finds other work in the same file.
You can [trace the exact line](docs/quickstart.md#trace-a-line-in-tonka) even if it has moved since the demo.

## Track your own work

Start in a Git repository. `init` creates `TONKA/` and adds a short section to `AGENTS.md`.

```console
$ tonka init
$ tonka new "Allow three retries" --area net
net-7f3k
```

Use the ID Tonka prints in a comment next to the code:

```js
// TODO(net-7f3k): set the retry limit
```

Commit the task file and the comment together. Add `Work: net-7f3k` as the last paragraph of the commit message.
When you replace the TODO with code, run `tonka done net-7f3k` and commit the deletion with the change and the same trailer.

The [quickstart](docs/quickstart.md) walks through both commits in a new repository.
If you already have TODOs, `tonka adopt` previews the diff without writing anything.

## Everyday commands

| What do you want to know? | Command |
| --- | --- |
| What's still open? | `tonka ls` |
| Where did I leave off? | `tonka resume <id>` |
| Which tasks did this branch touch? | `tonka review --base main` |
| Did this change leave broken references? | `tonka lint --changed --base main` |
| Which task changed this line? | `tonka why client.js:1 --explain` |

See [worked examples](docs/examples.md) or the [command reference](docs/commands.md) for flags, JSON and exit codes.

## For coding agents

Run `tonka help agents` for the workflow. On a branch named `<id>-topic`, `tonka resume` picks up the task without an ID.
The [optional skill](docs/install.md#for-coding-agents) uses the same CLI as you do.

## FAQ

**Do I need a server?** No. Open tasks are one-line files in `TONKA/`. The code holds the comments and Git keeps the history.
You can read all three without Tonka.

**Does it replace GitHub Issues?** Keep the discussion in your issue tracker. Use Tonka to link the implementation to specific lines and commits.
[Compare workflows](docs/comparison.md).

**What if we squash PRs?** If a task starts and finishes on the same branch, a squash can lose its file history.
[Export the closure trailers](CONTRIBUTING.md#squash-merges) before merging.

## Contributing

Start with the [contributing guide](CONTRIBUTING.md). The [design](docs/design.md) and [decision records](docs/adr/) explain the file format and Git conventions.

[MIT license](LICENSE) &middot; [Changelog](CHANGELOG.md) &middot; [Security](.github/SECURITY.md)
