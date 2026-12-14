# Tonka

Tonka links TODOs in your code to tasks and Git commits. After you delete a TODO,
`tonka why` can still find the task behind the change.

Try the CLI without a global install:

```sh
npx @udyat/tonka@VERSION --help
```

Or install it for all your projects:

```sh
npm install -g @udyat/tonka@VERSION
tonka --version
```

In a Git repository, `tonka init` creates `TONKA/` and adds instructions to `AGENTS.md`.
The [quickstart](https://tonka.udyat.dev/docs/) walks through a task in a new repository.

Use Node.js 22 or newer and Git. npm installs the matching native binary for macOS,
Windows or Linux with glibc on x64 or arm64. Leave optional dependencies enabled.

[Source](https://github.com/nilparra-dev/tonka) · [Commands](https://tonka.udyat.dev/docs/commands/) · [MIT license](https://github.com/nilparra-dev/tonka/blob/main/LICENSE)
