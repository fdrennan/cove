# Behaviour notes: what other IDEs do, in our words

This folder is the reading half of the clean room (docs/ideas-and-licences.md,
step 2, opened 2026-12-14). A session that has read restricted source writes
here, and only here. A separate session builds the feature from the note
alone. The building session never opens the restricted source.

## The research clones

Shallow clones taken 2026-12-14 to `/data/research/quarto-ide/<owner>--<repo>`
on the build host. They are about 2 GB on the second drive, not in
`supporting_docs/` and not in S3.

| Clone | Licence | May Cove use its code? |
|---|---|---|
| jolars--panache | MIT | Yes. `panache-parser` is a dependency (app/Cargo.toml) |
| quarto-dev--q2 | MIT | Yes, after its release (operator 2026-12-14: "q2 after its release") |
| quarto-dev--quarto-markdown, ck37--tree-sitter-quarto, jmbuhr--otter.nvim | MIT | Yes, with its notice |
| quarto-dev--quarto-nvim, quarto-dev--quarto-cli | MIT, with exceptions listed in COPYRIGHT | Read COPYRIGHT for the file first |
| **quarto-dev--quarto** | **AGPL-3.0** (the visual editor carries RStudio's panmirror) | **No.** Behaviour notes only |
| **posit-dev--positron** | **Elastic 2.0** (plus VS Code's MIT) | **No.** Behaviour notes only |
| **rstudio--rstudio** | **AGPL-3.0** | **No.** Behaviour notes only (also `.rstudio-src/`) |

The release gate (`onprem/compliance.py`, `cove.not-derivative`) compares
Cove's lines against the three restricted repositories as well as RStudio and
Inlet. A copy fails the release.

## What a note holds

One file per feature: `chunk-output.md`, `visual-editor.md`,
`yaml-completion.md`, `run-cells.md`, `build-pane.md`.

Each note describes:
- what the person sees and does;
- the states it can be in;
- its keys, as the function each key performs;
- the edge cases;
- what goes wrong.

A note contains no code, no identifiers from the source, no UI strings quoted,
no CSS and no icons. Write it so a person who never saw the program could
build the feature from it.

Start each note with:
- the date;
- which clone and commit was read (`git -C <clone> rev-parse --short HEAD`);
- the line "Read by a session that does not write Cove's code."
