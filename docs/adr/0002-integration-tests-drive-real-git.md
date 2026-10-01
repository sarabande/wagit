# Integration tests drive real git, not a mock

Tests that exercise repository behaviour build actual repositories in
temporary directories and run actual git against them, rather than
asserting against a mocked `GitService`. What is asserted is what git
actually did — the description git stored, the file the apply wrote, the
state the rebase stopped in.

`wagit-domain` and `wagit-app` are still tested against fakes and need no
git binary; the rule applies to the layer whose whole subject is what git
does.

## Considered options

Mocking `GitService` would make the suite faster and hermetic. It was
rejected because the bugs worth catching here are disagreements between
wagit's model of git and git's actual behaviour, and a mock encodes the
former — it cannot fail in the direction that matters.

## Consequences

Your own git configuration becomes part of the test environment, and a
global setting can make a test pass locally that fails on a clean machine.
Fixtures configure each temporary repository they create, CI pins a git
identity, and `DEVELOPING.md` lists the variables known to bite —
`GIT_EDITOR` and `diff.external` among them. This is a real cost, accepted
knowingly: see ADR 0004 for the case where it is load-bearing enough that
a test refuses to run rather than pass for the wrong reason.
