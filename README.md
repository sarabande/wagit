# wagit

A magit-style TUI for git.

Not a file browser with git commands bolted on. One status buffer that
folds from sections to files to hunks, and menus that appear where the
cursor already is — magit's organising idea, in a terminal, without Emacs.

```
Head:     main initial commit

v Untracked files (1)
notes.txt

v Unstaged changes (1)
modified   README.md
       @@ -1 +1,2 @@
  1  1  hello
     2 +world

v Staged changes (1)
modified   src.rs
       @@ -1 +1 @@
  1    -fn main() {}
     1 +fn main() { println!("hi"); }

v Recent commits
3975c5bca4b7 main initial commit                    Test                0s

n/p move  M-n/M-p skip siblings  tab toggle  S-tab toggle all  s stage
u unstage  k discard  c commit  z stash  l log
```

That footer is generated from the live keymap, so a rebound key shows its
new chord rather than the default.

## The idea

**One buffer, folded.** Untracked, unstaged, staged and recent commits are
sections of the same outline. `tab` folds a section, a file, or a hunk;
`S-tab` cycles the whole buffer. There is no separate diff view to open,
because the diff is already the row underneath.

**Act where the cursor is.** `s` stages whatever is under it — a section,
a file, or a single hunk — and `u` unstages the same way. The granularity
comes from where you are, not from a different command.

**Menus, not memorised flags.** Committing, branching, fetching, pushing,
rebasing, stashing, cherry-picking, applying patches, submodules and
subtrees each open a transient that shows the available switches and lets
you toggle them before running anything.

## Installing

```
cargo install wagit
```

Or from a clone:

```
cargo build --release
./target/release/wagit
```

Needs a `git` binary on `PATH`. Run it inside a repository.

## Architecture

Ports and adapters, one concern per crate.

| Crate | Depends on | Holds |
|-------|-----------|-------|
| `wagit-domain` | — | Entities and the `GitService` port. No I/O. |
| `wagit-view` | domain | The row model the renderer draws. No decisions. |
| `wagit-app` | domain, view | Session state, keymap, the transient engine. No I/O. |
| `wagit-render` | domain, view, ratatui | Turns a view into a frame. |
| `wagit-git` | domain, gix | The only crate that touches a repository. |
| `wagit` | everything | The composition root and the event loop. |

`wagit-domain` and `wagit-app` are tested against fakes and need no git
binary to run their suites. The integration tests that do need one build
real repositories in temp directories rather than mocking, so what is
asserted is what git actually did.

Long-running work — fetch, push, anything over the network — runs on its
own thread against a repository that thread opens for itself, so the event
loop never blocks on a remote.

## Status

Early - version 0.1.0. The status buffer, staging and committing work, and
most of magit's transients are in place: log, diff, branch, remote, fetch,
pull, push, merge, rebase, cherry-pick, revert, stash, tag, worktree,
submodule, subtree, notes, bisect and patch, alongside the log, refs,
cherry, diff and process buffers.

What is missing is mostly what needs Emacs: anything that hands the
terminal to an editor - an interactive rebase's todo list, `git commit`'s
message buffer - along with ediff and the rows that run an arbitrary shell
command. Those rows stay listed in their menus and are drawn dim, so a
menu shows what magit has, not only what wagit does.

Built and tested on Linux, against Rust 1.85 or newer. Other platforms are
unexercised rather than unsupported.

## License

MIT or Apache-2.0, at your option.
