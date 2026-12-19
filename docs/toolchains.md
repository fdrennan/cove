# Toolchains: what Cove can format, check, serve, test and debug

Measured 2026-12-08 with `cove tools matrix`, which runs every role of every
language on a small project with a planted problem. A formatter counts only if it
changed the sample. A checker counts only if it found the planted error. A
language server counts only if it answered `initialize`, a debug adapter only if
it answered DAP `initialize`, and tests only if they passed. An executable that
exists but does none of this is reported as **fails**. Run the command again
before quoting this table.

CVMFS provides the software and Cove provides the experience. Every tool below
comes from the stack (`ml ...`) and nothing is installed at run time. Caches
go to `~/.cache/cove/tools`, never into CVMFS.

## The matrix

| Language | Environment | Format | Diagnose | Language server | Test | Build | Debug | REPL |
|---|---|---|---|---|---|---|---|---|
| Rust | **loads** | **works**: rustfmt | **works**: cargo clippy | **works**: rust-analyzer | **works**: cargo test | **works**: cargo build | **works**: lldb-dap | missing |
| R | **loads** | **works**: styler | **works**: lintr | **works**: languageserver | **works**: testthat | - | missing | not probed: Cove's R session (kernel.rs) |
| Python | **loads** | **works**: black | **works**: python compile + mypy | missing | **works**: pytest | - | **works**: debugpy | not probed: Cove's Python session (kernel.rs) |
| Julia | **loads** | missing | **works**: Julia's parser | missing | **works**: Pkg.test | - | missing | not probed: Cove's Julia session (kernel.rs) |
| TypeScript | **loads** | missing | **works**: tsc (TypeScript 5.8, from code-server) | missing | **works**: node --test | - | missing | not probed: node |
| JavaScript | **loads** | missing | **works**: tsc --checkJs (TypeScript 5.8, from code-server) | missing | **works**: node --test | - | missing | not probed: node |
| HTML | **loads** | **works**: VS Code HTML language service (LSP formatting) | missing | **works**: VS Code HTML language server (code-server) | not probed: look (headless Chrome) | - | not probed: Chrome DevTools Protocol | missing |
| CSS | **loads** | **works**: VS Code CSS language service (LSP formatting) | **works**: VS Code CSS language service (LSP diagnostics) | **works**: VS Code CSS language server (code-server) | missing | - | not probed: Chrome DevTools Protocol | missing |
| JSON | **loads** | **works**: VS Code JSON language service (LSP formatting) | **works**: VS Code JSON language service (LSP diagnostics) | **works**: VS Code JSON language server (code-server) | missing | - | missing | missing |
| Quarto | **loads** | missing | missing | missing | missing | **works**: quarto render | missing | missing |
| Shell | **loads** | missing | **works**: bash -n | missing | missing | - | missing | not probed: Cove's shell session (kernel.rs) |
| C and C++ | **loads** | **works**: clang-format | **works**: clang -fsyntax-only | **works**: clangd | missing | - | **works**: lldb-dap | missing |

"loads" means the language's modules loaded and its own health check passed
(`check` in the registry). "not probed" means a Cove session (the REPLs) or
a browser (HTML) does the job, and the matrix does not drive those.

## How it fits together

- **The registry** is `app/src/host/toolchain/registry.json`, one entry per language:
  - extensions, project files and modules;
  - `env`: which environment sets carry its packages, and the set used when the project's own does not (an R-pinned project's Python file gets `env/Python`);
  - caches;
  - one entry per role. Each role has a tool and how it runs, or `missing` and why.

  Adding a language or a tool is an edit to this file. The matrix then proves it.
- **The manager** is `app/src/host/toolchain.rs`:
  - resolves a file to its language and project;
  - loads the modules;
  - runs the role;
  - parses the tool's output into one `Diagnostic` shape.

  It reads seven output forms: cargo JSON, lintr JSON, mypy, tsc, Julia's parser, bash and gcc/clang.

  HTML, CSS and JSON go through VS Code's own language servers, which ship inside the stack's code-server (`toolchain/lsp_once.rs`).
- **Completion as you type** (2026-12-19):
  - R, Python, Julia and the shell complete from their live session (`host/kernel.rs`, `boxcomplete`).
  - Every other language with a `language_server` role completes from that server, kept running per project (`host/lsp.rs`: at most two per language, closed after 10 idle minutes). That is CSS, SCSS and Less (properties, values, `$variables`, `@mixin`s), HTML, JSON, C and C++ (clangd) and Rust (rust-analyzer, inside a crate).
  - TypeScript and JavaScript complete from tsserver, which speaks its own protocol, so they carry a separate `completion` role with `via: tsserver` (`host/tsserver.rs`). The server is TypeScript 5.8 from code-server's own copy.
  - The editor shows its built-in word list (`syntax.rs`) at once and swaps in the server's answer when it arrives. A server that is slow or missing leaves the list as it was.
- **The same tools reach everyone through four routes:**
  - **People in Cove's editor:** Format (Ctrl+Shift+A) and Check (Ctrl+Shift+E) in the editor bar, with a Problems strip whose rows jump to the line.
  - **Agents:** `tools format|check|test FILE` is on PATH in every local-model turn. After a turn that changed files, Cove runs `tools check` on them and gives the model any errors to fix before it builds.
  - **Terminals and scripts:** `cove tools which|format|check|test|build|matrix|registry`. The exit status is 0 on a pass, 1 on a fail and 2 when no tool fills the role.
  - **The host API:** `Query::Toolchain`, `FormatCode`, `Diagnose` and `RunTests`.

## Defaults, and why

- **R formats with styler** and is checked with lintr. Air is not used.
- **Python formats with Black** until Ruff works. The stack's Ruff 0.15.20 has no binary: its wheel's RECORD lists only the Python shim, so `python -m ruff` fails. The fix was referred to ndexr.ndexr.io as #1057. Ruff becomes the default once it runs, and Black stays available.
- **Python is checked** by a syntax pass, then mypy.
- **Pyright is not in the stack.** It needs the Node tool bundle described below.
- **pytest runs with plugin autoload off.** The env's site library carries hundreds of packages, and pytest imported every plugin they register: 84 s before the first test, against 3 s with autoload off. A project that needs a plugin names it in `addopts = "-p pytest_cov"`.

## Probe detail

- rust environment: works - rustc 1.96.0 (ac68faa20 2026-05-25) (built from a source tarball) (0.8 s)
- rust format: works - reformatted src/main.rs (36 -> 51 bytes) (0.1 s)
- rust diagnose: works - found 2 in the sample: 2:9 unused variable: `unused` (1.0 s)
- rust language_server: works - initialized; offers completion, hover, signatureHelp, definition, references, documentSymbol, rename, codeAction, documentFormatting, inlayHint, diagnostic, semanticTokens (0.2 s)
- rust test: works - passed in the sample project (1.0 s)
- rust build: works - passed in the sample project (0.5 s)
- rust debug: works - answered DAP initialize; supports supportTerminateDebuggee, CompletionsRequest, ConditionalBreakpoints, ConfigurationDoneRequest, DataBreakpoints, DelayedStackTraceLoading, DisassembleRequest, EvaluateForHovers (0.4 s)
- rust repl: missing - Rust has no REPL; a crate is built and run (0.0 s)
- r environment: works -  (1.5 s)
- r format: works - reformatted R/a.R (20 -> 29 bytes) (1.1 s)
- r diagnose: works - found 6 in the sample: 1:2 Put spaces around all infix operators. (1.0 s)
- r language_server: works - initialized; offers completion, hover, signatureHelp, definition, references, documentSymbol, rename, codeAction, documentFormatting, inlayHint, semanticTokens (18.0 s)
- r test: works - passed in the sample project (1.9 s)
- r debug: missing - no R debug adapter in the stack: vscDebugger and Ark are not built yet (0.0 s)
- python environment: works - python -m black, 26.5.1 (compiled: no) (1.5 s)
- python format: works - reformatted src/a.py (25 -> 27 bytes) (0.4 s)
- python diagnose: works - found 1 in the sample: 2:16 Unsupported operand types for + ("int" and "str") (0.7 s)
- python language_server: missing - no Python language server in the stack: Pyright is not built (needs a Node package bundle), pylsp and jedi-language-server are not installed (0.0 s)
- python test: works - passed in the sample project (0.8 s)
- python debug: works - answered DAP initialize; supports ClipboardContext, CompletionsRequest, ConditionalBreakpoints, ConfigurationDoneRequest, DebuggerProperties, DelayedStackTraceLoading, EvaluateForHovers, ExceptionInfoRequest (2.1 s)
- julia environment: works - julia version 1.11.7 (0.1 s)
- julia format: missing - JuliaFormatter.jl is not in the stack's Julia depot (0.0 s)
- julia diagnose: works - found 1 in the sample: 4:13 syntax error near: end function g( └ ── Expected `)` (0.7 s)
- julia language_server: missing - LanguageServer.jl is not in the stack's Julia depot (0.0 s)
- julia test: works - passed in the sample project (13.8 s)
- julia debug: missing - DebugAdapter.jl is not in the depot; Debugger.jl is, as a REPL debugger only (0.0 s)
- typescript environment: works - v22.22.2 (1.8 s)
- typescript format: missing - Prettier is not in the stack (0.0 s)
- typescript diagnose: works - found 1 in the sample: 1:7 Type 'string' is not assignable to type 'number'. (3.8 s)
- typescript language_server: missing - typescript-language-server is not in the stack (tsserver is, but speaks its own protocol, not LSP) (0.0 s)
- typescript test: works - passed in the sample project (1.8 s)
- typescript debug: missing - js-debug ships only as a VS Code extension in code-server; the standalone js-debug DAP server is not in the stack (0.0 s)
- javascript environment: works - v22.22.2 (0.3 s)
- javascript format: missing - Prettier is not in the stack (0.0 s)
- javascript diagnose: works - found 1 in the sample: 2:3 Property 'missing' does not exist on type '1'. (2.6 s)
- javascript language_server: missing - typescript-language-server is not in the stack (0.0 s)
- javascript test: works - passed in the sample project (1.0 s)
- javascript debug: missing - the standalone js-debug DAP server is not in the stack (0.0 s)
- html environment: works - v22.22.2 (0.1 s)
- html format: works - reformatted index.html (40 -> 54 bytes) (1.4 s)
- html diagnose: missing - HTMLHint and html-validate are not in the stack; the HTML language service reports no diagnostics (0.0 s)
- html language_server: works - initialized; offers hover, signatureHelp, definition, references, documentSymbol, rename, documentFormatting, diagnostic (1.3 s)
- html repl: missing - not applicable (0.0 s)
- css environment: works - v22.22.2 (0.1 s)
- css format: works - reformatted style.css (13 -> 18 bytes) (0.6 s)
- css diagnose: works - found 1 in the sample: 1:5 Unknown property: 'colr' (0.7 s)
- css language_server: works - initialized; offers hover, definition, references, documentSymbol, rename, codeAction, documentFormatting, diagnostic (0.7 s)
- css test: missing - not applicable (0.0 s)
- css repl: missing - not applicable (0.0 s)
- json environment: works -  (0.0 s)
- json format: works - reformatted data.json (18 -> 39 bytes) (0.9 s)
- json diagnose: works - found 1 in the sample: 1:9 Trailing comma (0.9 s)
- json language_server: works - initialized; offers hover, documentSymbol, codeAction, documentFormatting, diagnostic (0.7 s)
- json test: missing - not applicable (0.0 s)
- json debug: missing - not applicable (0.0 s)
- json repl: missing - not applicable (0.0 s)
- quarto environment: works - 1.9.38 (0.4 s)
- quarto format: missing - no Quarto formatter; code cells are formatted by their language's formatter (not yet routed) (0.0 s)
- quarto diagnose: missing - no YAML language server in the stack for front matter; embedded cells not yet mapped (0.0 s)
- quarto language_server: missing - the Quarto extension's language server is in the stack only as a VS Code extension (code-server-extensions) (0.0 s)
- quarto test: missing - not applicable (0.0 s)
- quarto build: works - passed in the sample project (2.9 s)
- quarto debug: missing - not applicable (0.0 s)
- quarto repl: missing - cells run in their language's Cove session (0.0 s)
- shell environment: works - GNU bash, version 5.3.15(1)-release (x86_64-pc-linux-gnu) (0.1 s)
- shell format: missing - shfmt is not in the stack (0.0 s)
- shell diagnose: works - found 2 in the sample: 2:1 syntax error near unexpected token `then' (0.1 s)
- shell language_server: missing - bash-language-server is not in the stack (0.0 s)
- shell test: missing - not applicable (0.0 s)
- shell debug: missing - not in the stack (0.0 s)
- c environment: works - clang version 19.1.7 (0.5 s)
- c format: works - reformatted a.c (24 -> 25 bytes) (0.2 s)
- c diagnose: works - found 1 in the sample: 1:26 expected expression (0.2 s)
- c language_server: works - initialized; offers completion, hover, signatureHelp, definition, references, documentSymbol, rename, codeAction, documentFormatting, inlayHint, semanticTokens (0.2 s)
- c test: missing - no project test convention; ctest when CMake is used (0.0 s)
- c debug: works - answered DAP initialize; supports supportTerminateDebuggee, CompletionsRequest, ConditionalBreakpoints, ConfigurationDoneRequest, DataBreakpoints, DelayedStackTraceLoading, DisassembleRequest, EvaluateForHovers (0.2 s)
- c repl: missing - not applicable (0.0 s)

## What is missing, and what fills it

These are ordered by the brief's priority: formatting, completion, diagnostics, execution, testing.

1. **A Node tool bundle** (one easyconfig of npm packages, installed at build time):
   - Prettier: format for TypeScript, JavaScript and Markdown;
   - typescript-language-server: the TS/JS language server;
   - Pyright: the Python language server;
   - bash-language-server;
   - html-validate: HTML diagnostics;
   - stylelint.

   It fills five missing cells. Owner: the stack (ndexr.ndexr.io).
2. **A Julia depot** with JuliaFormatter, LanguageServer, JET and DebugAdapter (Revise for sessions). It fills Julia's format, language server and debug.
3. **shfmt and shellcheck** (Go and Haskell binaries; shellcheck has a static release). They fill shell format and give bash a real checker beyond `bash -n`.
4. **An R debug adapter** (vscDebugger, or Ark when it builds). It fills R debug.
5. **js-debug's standalone DAP server** (from the vscode-js-debug release). It fills TS/JS debug.
6. **Quarto**: format and check each code cell with its language's tools, and its front matter with a YAML language server. This is Cove work once the cells are mapped.
