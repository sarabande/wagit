# Dependency direction is enforced, not documented

wagit is ports-and-adapters across six crates, and the direction of those
dependencies is a rule rather than a description: `wagit-domain` depends on
`thiserror` alone, `wagit-git` is the only crate that may name `gix`, and
no crate above the composition root may name a terminal library at all.
This is enforced by the manifests — the forbidden crates are simply not
dependencies, so their types are unnameable — and by a `PreToolUse` hook
that checks both the manifest and the source of every edit under `crates/`.

## Why it needs enforcing rather than stating

A layer violation does not arrive looking like one. It arrives as an
innocent one-liner ("just handle this one key here") plus a one-line
manifest edit, and neither half looks wrong in review. Documentation
cannot catch that; an absent dependency can.

## Consequences

`wagit-app` defines its own `Key` type and the binary converts
`crossterm`'s events into it at the event loop. That duplication is the
price of the rule and is not a candidate for de-duplication — collapsing
it would put a terminal library back into the session layer, which is the
one thing the arrangement exists to prevent.
