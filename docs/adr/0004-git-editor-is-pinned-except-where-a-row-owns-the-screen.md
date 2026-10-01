# GIT_EDITOR is pinned on every git invocation except where a row owns the screen

wagit runs inside the alternate screen and cannot hand the terminal to an
editor and take it back mid-command, so every ordinary git invocation
carries `GIT_EDITOR=true` — git's own escape hatch for "accept whatever is
in the buffer". The exception is the small set of rows whose entire
purpose is to open an editor: those hand the terminal over deliberately,
and there `GIT_EDITOR` is left unpinned so git resolves the editor by its
normal rules.

Magit does the same thing from the other side, pointing `GIT_EDITOR` at
`emacsclient` so Emacs hosts the buffer.

## Consequences

`GIT_EDITOR` outranks `core.editor` in git's precedence, so a developer
shell that exports it defeats the editor an editor-row test installs — and
the test would pass for the wrong reason. Rather than allow a false green,
those tests assert on the environment first and fail with the remedy in
the message (`env -u GIT_EDITOR cargo test`). This is the concrete case
that ADR 0002's "your git config is part of the test environment" warns
about, and the reason the warning is not merely advisory.
