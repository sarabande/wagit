# Every buffer re-reads itself

`G` re-reads every buffer that exists. That was eight near-identical
methods on the session and a hand-written array naming them; it is now one
interface each buffer implements, walked over a single list of buffer
kinds.

## Why

A 2026-08-22 review considered unifying the session's buffer handling and
**rejected it**, reasoning that every buffer-keyed site is an exhaustive
`enum` match the compiler already checks, so leaving a buffer out is a
build failure rather than a silent gap. That reasoning was right — and
still is — for looking up the active buffer, burying one, and building the
header and margin. This changes none of those.

It was wrong about refresh, because refresh had grown an *array* beside
those matches, and an array checks nothing. Two of its eight entries had
nothing asserting them at all.

The review also set a revisit condition: "only if a sixth buffer type
actually lands". Four have since, and the count it reasoned from — five
buffer types — is now ten.

## Considered options

**The full registry** — unifying the header, margin, bury and
active-lookup matches too. Rejected: those are compiler-checked, which is
precisely the property the original verdict identified, and it holds. A
count of the parallel per-buffer structures also came out higher than
either review had it, because row-building has its own enum; unifying all
of them is a much larger change than the one being argued for.

**Only making the array iterate**, leaving eight duplicated methods.
Rejected: it fixes the silence without removing the duplication that
produced it.

## Consequences

Adding a buffer kind is now a compile error until it is handled, where it
was previously a silent omission from one array. The kind and the list of
kinds are emitted from a single declaration, so they cannot diverge — the
first attempt left the list hand-written and guarded by a test, and the
test turned out to assert a tautology, since the obvious one iterates the
list it is meant to be checking.

Each buffer's re-read moved onto the buffer. As session methods each had
to clone its query, drop the borrow, and re-borrow the buffer mutably;
holding `&mut self` with the service passed in, that disappears.

The single-buffer refresh keeps its exhaustive match rather than becoming
iteration, because its arms are not uniform: the status buffer's content
is the snapshot, and the shortlog buffer deliberately does nothing —
Magit's has no refresh function at all. Iterating would turn a recorded
Magit fact into an accidental-looking blank.
