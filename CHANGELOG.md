# Changelog

The CLI and `tonka-core` share a [semantic version](https://semver.org/). Before 1.0, breaking changes move to the next minor version. Patch releases keep the same commands and output formats. Release candidates use `-rc.N`. The JSON schema and `TONKA/` format have their own version numbers.

## [0.1.0-rc.1](https://github.com/nilparra-dev/tonka/releases/tag/v0.1.0-rc.1) (2026-12-13)

First installable candidate. It reads `TONKA/` format 2 and emits JSON schema 1. If the repository still has a single `TONKA` file, follow the [migration guide](docs/migration.md) before writing items.

- Track open work in one file per item. `new`, `edit`, `done` and `reopen` manage the files. Git records closures.
- Preview plain TODO comments with `adopt`. Only `--write` changes files.
- Look up work by ID, line or path with `show`, `resume`, `why` and `near`. `review --trailers` exports closures for squash merges.
- Check references with `lint` or `lint --changed`. Use `doctor` to check the installed binary and repository setup.
- Each native archive includes the executable, MIT license, third-party notices and matching agent skill. `--version` reports the source commit when available.
