//! `Repository::open` used to require the exact worktree root: `gix::open`
//! documents itself as "possibly expanding path to path/.git if path is a
//! work tree dir", with no upward search at all, unlike `git` itself (every
//! `git` subcommand resolves the toplevel from wherever it's run). So
//! launching wagit from a subdirectory of a repository failed outright,
//! where a plain `git status` there works fine.

mod support;

use support::init_repo;

use wagit_git::Repository;

#[test]
fn opening_from_a_nested_subdirectory_finds_the_repository_root() {
    let dir = init_repo();
    let nested = dir.path().join("a").join("b");
    std::fs::create_dir_all(&nested).expect("create nested subdirectory");

    let repo = Repository::open(&nested).expect("open should discover the repository root");

    assert_eq!(
        repo.workdir()
            .canonicalize()
            .expect("canonicalize discovered workdir"),
        dir.path().canonicalize().expect("canonicalize repo root"),
    );
}
