# wagit

A magit-style TUI for git: one status buffer that folds from sections to
files to hunks, with menus that appear where the cursor already is.

Where a concept is a direct port of Magit's, wagit keeps Magit's name for
it. A term below that differs from Magit's is a deliberate choice, not an
oversight.

## The buffer

**Buffer**:
One view of the repository, with its own rows, cursor and fold state.
wagit shows one at a time.
_Avoid_: view, pane, window, tab

**Status buffer**:
The single scrolling view of a repository's current state — what is
untracked, unstaged, staged, stashed, and where HEAD sits.
_Avoid_: main view, main screen, dashboard

**Section**:
A foldable region of a buffer, and the unit almost every command acts on.
Sections nest, and foldability goes all the way down: a section holds
files, a file holds hunks, and a hunk holds its own body. A hunk is a
section too — what makes a row foldable is having content, not having
children.
_Avoid_: group, block, category

**Hunk**:
A contiguous run of changed lines within one file's diff — the smallest
thing that can be staged on its own, and the innermost section.

**Node**:
One addressable line of the status buffer, whatever its depth. What the
cursor sits on and what the renderer draws.
_Avoid_: item, entry, line

## Menus

**Transient**:
A menu bound to a key, listing the commands available from where the
cursor is. Magit's organising idea and Magit's own word for it.
_Avoid_: popup, dialog, palette, menu

**Row**:
One line of a transient — a command the user can invoke, or a setting
they can change, bound to its own key.

**Tag**:
A row's identifier within its own transient's table. Tags are meaningful
only relative to the table that issued them; two tables number
independently.
_Avoid_: id, code, action number

**Switch**:
A row that toggles a flag on the command a transient will run.

**Argument**:
A row that carries a value rather than a flag.

**Prompt**:
A single-line input opened over the buffer to collect one piece of text,
optionally offering candidates to complete against.

**Prompt context**:
What a prompt was opened *on* — the value the row already knew, which its
answer will be combined with. Belongs to one prompt, and does not outlive
it.
_Avoid_: payload, pending state, parked value

**Modal**:
Whatever currently sits over the status buffer and takes keys before it
does — a transient, a prompt, or a confirmation.

**Prefix argument**:
A boolean armed by its own key and spent by the very next command,
whether or not that command reads it. Emacs' `current-prefix-arg`, and
the thing a row means by "with a prefix argument". Boolean rather than
numeric because every row that asks for one only asks whether it is set.
_Avoid_: universal argument, count, repeat count, modifier

**Armed** / **spent**:
What happens to the prefix argument, in that order. Armed is set and
waiting; spent is consumed by the next command and gone. A row that asks
a question copies it onto the prompt as a prompt context, because the
answer arrives after it has been spent.
_Avoid_: set/cleared, pending/consumed, sticky

## Work

**Job**:
A unit of git work a row hands back to be run, rather than running
itself. Rows decide *what* should happen; they never perform I/O.

**Terminal job**:
A job that needs the screen — one that hands the terminal to an editor
and takes it back. Distinct in kind from a background job, not a
background job with a flag set.

**Background job**:
A job that runs off the event loop so a slow remote never freezes the
interface.

**Driver**:
The keypress and everything it produced, taken as one unit: the key, the
work it handed back, the result coming back, and any repointing or quit
that followed.
_Avoid_: dispatcher, controller, event loop

**Runner**:
How a job is actually carried out. The one thing that differs between a
real session and a test, and therefore the only thing either has to
supply for itself.
_Avoid_: executor, worker, backend

**Session**:
The state of one wagit run against one repository: what is open, what is
folded, where the cursor is, and what work is outstanding.

**Repointing**:
Moving a live session to a different worktree without restarting it.
