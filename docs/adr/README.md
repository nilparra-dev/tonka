# Architecture decision records

One file per decision that is hard to reverse. Once a record is accepted it is not edited, only marked as superseded by a newer one.

Most of these are formats, not code. `tonka` stores no state of its own, so the things that are expensive to change are the ones that end up in other people's repos: the anchor syntax, the ID format, the items directory, the trailer and the output agents parse.

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-rust.md) | Write the CLI in Rust | Accepted |
| [0002](0002-anchor-syntax.md) | `TODO(id)` anchors found by a regex, not a comment parser | Accepted |
| [0003](0003-id-format.md) | Area prefix plus four Crockford base32 characters | Accepted |
| [0004](0004-items-file-format.md) | One line per open item, sorted by ID, closed items deleted | Superseded by 0007 |
| [0005](0005-commit-trailer.md) | Link commits with a `Work:` trailer | Accepted |
| [0006](0006-output-contract.md) | Text and JSON output are a versioned contract | Accepted |
| [0007](0007-one-file-per-item.md) | One file per open item in `TONKA/` | Accepted |
| [0008](0008-agent-activation.md) | Global rule, skill and `AGENTS.md` section for agents | Accepted |
| [0009](0009-squash-closures.md) | Preserve closed items in squash commits | Accepted |

ADR-0004 was replaced after real merge tests showed that adjacent closes and adjacent add/close pairs conflict in a single sorted file. ADR-0007 keeps different items on different paths.
