# Background work opens its own repository handle

Long-running work — fetch, push, anything over the network — runs on its
own thread, and that thread opens the repository for itself from a path
rather than borrowing the session's handle. The event loop therefore never
blocks on a remote, and no repository handle is shared across threads.

## Why not share the handle

Sharing would mean either a lock the event loop can contend on, which
reintroduces the stall the thread exists to avoid, or a `Sync` requirement
on every backend the `GitService` port might have. Passing a path costs one
open per background job and keeps both problems out of the design.

## Consequences

A job sees the repository as it is when the thread opens it, not as the
session last read it. Opening the worktree and adopting it as the session's
are separately observable for the same reason: an open can succeed while
the session still declines to move to it, so a runner that performs the
open cannot be the thing that decides the session has moved.
