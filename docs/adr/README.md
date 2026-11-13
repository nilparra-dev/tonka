# Architecture decision records

One file per decision that is hard to reverse. Once a record is accepted it is not edited, only marked as superseded by a newer one.

Most of these are formats, not code. `tonka` stores no state of its own, so the things that are expensive to change are the ones that end up in other people's repos: the anchor syntax, the ID format, the items file, the trailer and the output agents parse.

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-rust.md) | Write the CLI in Rust | Accepted |
| [0002](0002-anchor-syntax.md) | `TODO(id)` anchors found by a regex, not a comment parser | Proposed |
| [0003](0003-id-format.md) | Area prefix plus four Crockford base32 characters | Proposed |
| [0004](0004-items-file-format.md) | One line per open item, sorted by ID, closed items deleted | Proposed |
| [0005](0005-commit-trailer.md) | Link commits with a `Work:` trailer | Proposed |
| [0006](0006-output-contract.md) | Text and JSON output are a versioned contract | Proposed |

The formats stay proposed until the walking skeleton has used them on a real repo.
