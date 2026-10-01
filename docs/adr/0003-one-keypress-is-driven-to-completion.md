# One keypress is driven to completion by the Driver, not by its caller

`App::handle_key` is only half of what a keypress does. The other half is
a protocol the session states but cannot hold: a row hands work back, the
result has to return through `job_finished`, a repointing arrives as a
path, and the quit row ends the session — four obligations, in order.
`Driver::drive` owns that sequence. The only thing that genuinely varies
between the real event loop and a test is how a job actually gets run, and
that is the `Runner` seam.

## Why

While the protocol was merely stated, every caller reimplemented it. The
composition root honoured all four obligations; thirty-nine hand-written
test helpers across two crates honoured different subsets, and two
honoured almost none — asserting against a session that never ran the work
it was handed (issue #110). This was not carelessness: the interface
promised nothing, so each caller defended against what it imagined the
protocol might do.

## Consequences

The protocol methods are `pub(crate)`, so the wrong sequence is not
expressible from outside the crate and no guard rule is needed to say so.
A test and the event loop now traverse identical driver logic rather than
two hand-written approximations of it.

Running a job is **two `Runner` methods with different return types**,
because a terminal job is not a background job with a flag set. "An editor
row must never go to a worker" used to be a sentence in a doc file and one
hand-written assertion; it is the signature now.

Drawing and the busy frame stay outside, in the composition root —
`wagit-render` is unreachable from `wagit-app` by ADR 0001.
