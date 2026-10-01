# A prompt carries what it was opened on

A row that opens a prompt usually knows something the answer has to be
combined with — the file being renamed, the branch whose upstream is being
set. The prompt now carries that value as its context, rather than the row
parking it in a field on the session for the handler to pick back up.

## Why

The prompt type had always had a slot for this and it was pinned to the
unit type, so seven flows parked their payload on the session instead: set
in one place, taken in another, with nothing pairing the two. The slot was
not missing, only unused — and two workarounds had grown around its
absence, one of which had outlived its own justification by months (see
Consequences).

## Considered options

**Give confirmations the same context.** Rejected: every converted flow
opens a prompt, and none is answered by a confirmation, so it would have
been a channel with no user.

**Move all the parked values.** Rejected. Four remain, and they are not
the same shape: three are *accumulators* — refined in place across several
modals as each answer narrows a plan a later one carries out — and a
prompt context belongs to one prompt. The fourth is a session-scoped memo
that must survive the prompt that set it, or a question already answered
gets asked again. A shared naming prefix was not evidence of a shared
shape.

## Consequences

The context has no default, so every prompt says what it was opened on.
A payload set and never read would pass a green test suite, so each
converted flow was checked by mutating its value at the point it is set;
one such check surfaced a switch that reached a prompt with no test
observing it.

One workaround is retired outright: a general facility for excluding a
single candidate from every picker a prompt opened, which existed because
a step could not see what the prompt was opened on. Steps have been able
to see it since an unrelated change, and nothing recorded that, so the
facility outlived its reason. The rule now lives with the candidates it
applies to and the engine carries nothing for it — complexity reduced
rather than relocated.

One node was still blind to the context when this was written — the
function computing a step's wording — which left a separate escape hatch
for prompt wording in place. That is closed: a step's wording now sees
what the prompt was opened on and may build a string, so the escape hatch
is gone and one prompt that had narrowed its wording for want of it says
what Magit says.
