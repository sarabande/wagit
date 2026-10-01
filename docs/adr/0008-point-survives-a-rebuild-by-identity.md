# Point survives a rebuild by identity

Rebuilding the rows puts point back on the row it was on, found by naming
that row rather than by remembering its number. Every path that rebuilds
gets this, because it lives inside the rebuild rather than at the callers.

## Why

The cursor was a row index, preserved across a rebuild by clamping it to
the new length. So anything that changed how many rows there are — a
refresh, a fold elsewhere in the buffer, a level command, a background job
reporting — left point at row *N*, and row *N* was now a different row.

That is not what magit does, and the difference is not incidental.
`magit-section-goto-successor--same` records the section point was in as a
`magit-section-ident` and finds *that* section in the new tree, restoring
the line and character offset within it. The absolute buffer position is
never what is restored. Magit's identities are structural — `((hunk nil
(1 4) (1 4)) (file . "a.txt") (unstaged) (status))` — and this reproduces
that shape: a section kind, a path under its section, a hunk under its
path by its line ranges.

The clamp was most visible where it was least acceptable. A background job
finishing refreshes the buffer without the user pressing anything, so
point could move while they were reading.

## Considered options

**Fix it at the call sites.** Rejected. There are 44, spread over 12
files, and any new one would silently opt out — the failure mode is a
cursor that quietly drifts, which no test written for the *feature* being
added would catch. Doing it inside the rebuild means the 44 call sites did
not change at all, and the change was one function.

**Anchor by ordinal rather than by structure.** Rejected for hunks
specifically: staging an earlier hunk renumbers the ones after it, so an
ordinal finds a different hunk. This is the same reasoning that made file
fold state keyed by path alone wrong, one level down. Hunks are named by
their ranges, which is why the row model carries them (#135).

**Name every row kind.** Rejected as speculative. Only the kinds point can
come to rest on need naming — the rows `navigable_stops` admits. Content
rows (diff lines, spacers, a `--graph` fork/join line, a `++header`
block's lines) are reachable only by line motion, resolve to no identity,
and fall back to the clamp.

> The decision is unchanged, but the *examples* have twice gone stale, so
> read the rule and not the list. This one named diffstat lines until #143
> found them to be sections, and treated a revision buffer's header block
> as one row until #148 found each line below the blank to open a child
> section of `(headers)`. Both gained names on becoming stops, which is
> the rule working rather than an exception to it.

## Consequences

A caller that means to move point elsewhere still wins, by selecting after
the rebuild; `show_level_at` does exactly that, landing on the section it
collapsed rather than on the row point started from. That ordering is the
mechanism, so it needs no special case.

> **Nothing distinguishes that mechanism from its absence.** Deleting
> `show_level_at`'s re-select leaves the whole workspace green (measured
> 2026-09-09, during #150): this ADR's own restore already puts point on
> a surviving row, because the row point was on and the section it
> belongs to often share an identity. The claim above is the *design*,
> and it is currently untested — `show_level_at_1_from_a_diff_line_shuts_
> its_section_and_moves_point` starts from an anchorless row precisely so
> it would bite, and does not. What would need a test is a case where the
> two answers differ: a row whose own anchor survives the fold, but is
> not the section the level command walked to.

**When the row is genuinely gone, this still clamps**, which is a
placeholder rather than an answer. Magit walks a related-section chain
instead — a type swap between `staged`/`unstaged` and `unpushed`/
`unpulled`, then the vanished row's next sibling, its previous sibling,
its parent, recursively. That is #137, and the commonest case in the
application reaches it: staging the last unstaged file destroys the
section you were working through.

Anchoring costs a scan of the node list per rebuild, on a list already
rebuilt from scratch in the same call.
