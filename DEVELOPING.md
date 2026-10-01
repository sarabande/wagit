# Developing wagit

## What you need

- **Rust 1.85 or newer**, edition 2024. Nothing beyond stable is used.
- **A `git` binary on `PATH`.** Much of the test suite drives real git
  against real repositories rather than mocking it, so the binary is a
  test dependency, not just a runtime one. Git 2.32 or newer covers
  everything — the sparse-index tests use `git sparse-checkout
  --sparse-index`, which older versions do not have.
- **Linux** is what wagit is built and tested on. Other platforms are
  unexercised rather than unsupported.

No other toolchain, no build script, no code generation. `cargo` is the
whole build system.

## Build, run, test

```sh
cargo build --workspace
cargo test --workspace          # ~800 tests, a few seconds
cargo run -p wagit              # run it, from inside a git repository
```

Running it needs a terminal: wagit takes over the alternate screen, so
`cargo run` piped into something else will not do anything useful.

## What CI enforces

Three commands, and a warning is a failure:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

CI sets `RUSTFLAGS: -D warnings`, so a warning breaks the build. There is
no `rustfmt.toml` or `clippy.toml` — both run on stock defaults, which
means formatting is never a review comment.

CI also sets a global git identity (`init.defaultBranch`, `user.name`,
`user.email`) before running tests. The fixtures configure each temporary
repository they create, but `git commit` still wants a default branch name
it is willing to use. Locally you almost certainly have all three already.

## How the workspace is arranged

The crate table in the README says who depends on whom. The part worth
saying here is that **the direction is a rule, not a description**, and it
is enforced by the manifests rather than by discipline:

- `wagit-domain` holds entities, use cases and the `GitService` port. Its
  only dependency is `thiserror`. It performs no I/O.
- `wagit-git` is the only crate that touches a repository. `gix` types
  never appear above it.
- `wagit-app` is the session: state, keymap, the transient (popup) engine.
  It depends on neither `ratatui` nor `crossterm` — it defines its own
  `Key`, and the binary converts terminal events into one. Those crates
  are not among its dependencies, so their types are unnameable there.
- `wagit-view` is the contract between the session and the renderer: the
  row model and the view. It makes no decisions; state arrives resolved.
- `wagit-render` turns a view into a frame and can reach no further: it
  takes a `&View`, never an `&App`.
- `wagit` is the composition root and the event loop.

If a change needs something new on screen, add it to the view and build it
in the session, rather than widening what the renderer can see.

`CONTEXT.md` is the glossary — what a section, a transient, a row and a
terminal job each are, and which word wins where Magit and common usage
disagree. `docs/adr/` records the decisions behind the arrangement above:
why the direction is enforced rather than documented, why the tests drive
real git, and why one keypress is driven to completion by the `Driver`.
Read the ADR for an area before changing it; a decision reversed by
accident is the expensive kind.

## Where a test goes

| Directory | For | Runs git? |
|---|---|---|
| `wagit-domain/tests/` | which calls a use case makes, and in what order | no — recording fakes |
| `wagit-git/tests/` | anything that depends on what git *actually does* | yes, real repos in temp dirs |
| `wagit-app/tests/` | session behaviour end to end | yes |
| in-file `mod tests` | pure functions: layout, parsing, formatting | no |

Two rules of thumb that decide most cases: don't reach for a fake to test
git's behaviour, and don't spin up a repository to test one branch of an
`if`.

Session tests drive `App` the way the binary does — keys in through
`handle_key`, state out through `view()`. That is the whole contract;
reaching past it into internals is what the view exists to prevent.

Tests assert on observable outcomes rather than on wagit's own view of
them. A staging test checks `git status --porcelain`; an apply test checks
the file on disk. When the two disagree, the file is right.

## Things that will bite you

- **`GIT_EDITOR`.** wagit sets `GIT_EDITOR=true` on every git invocation,
  because it owns the terminal and cannot hand it to an editor and take it
  back. If your own shell exports `GIT_EDITOR`, a test that should catch a
  missing one will pass anyway. Check editor-related behaviour with
  `env -u GIT_EDITOR cargo test`.
- **`diff.external`.** If your global git config sets one, a `git diff` you
  run by hand to compare against wagit will not produce a unified diff at
  all. Pass `--no-ext-diff`.
- **Your git config is part of the test environment.** The suite drives
  real git, so a global setting of yours can make a test pass here and
  fail on a clean machine. It has happened: `push.default = current` makes
  a push reach the remote and fail with one message where a default config
  refuses earlier with another, and `diff.renames = copies` changed the
  order files came back in. Fixtures pin what they depend on per
  repository for this reason. To check a change the way CI will see it:

  ```sh
  printf '[init]\n\tdefaultBranch = main\n[user]\n\tname = CI\n\temail = ci@example.com\n' > /tmp/ci-gitconfig
  GIT_CONFIG_GLOBAL=/tmp/ci-gitconfig GIT_CONFIG_SYSTEM=/dev/null cargo test --workspace
  ```
- **Parity is checked, not recalled.** wagit reproduces Magit's behaviour,
  and where a comment says what Magit does, it was read from the Elisp
  source or dumped from a running Emacs. If you change behaviour to match
  Magit, check the real thing first — recalled Magit behaviour has been
  wrong often enough here to be worthless as evidence.
- **Rows Magit has that wagit cannot run are listed and drawn dim**, in
  their exact position, rather than omitted. A menu shows what Magit has,
  not only what wagit does — so an unimplemented row is a visible gap and
  not a silent one.
