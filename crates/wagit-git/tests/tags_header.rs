// `magit-insert-tags-header` (magit-status.el:681), which is **not**
// `git describe --tags`. Every expectation here was dumped from a real
// Doom Magit status buffer rather than recalled - the header reads
// `Tag: v1`, `Tag: v1 (3)` or `Tags: v1 (1), v2 (1)`, and is omitted
// entirely when neither tag exists.
//
//     (let* ((this-tag (magit-get-current-tag nil t))
//            (next-tag (magit-get-next-tag nil t))
//            ...
//            (both-tags (and this-tag next-tag t)))
//       (when (or this-tag next-tag)
//         (insert (format "%-10s" (if both-tags "Tags: " "Tag: ")))
//         ...))

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

/// A commit whose only job is to move `HEAD` on.
fn commit(repo: &std::path::Path, name: &str) {
    std::fs::write(repo.join(name), format!("{name}\n")).expect("write");
    run(repo, &["add", name]);
    run(repo, &["commit", "-q", "-m", name]);
}

fn branch_of(repo: &std::path::Path) -> wagit_domain::types::Branch {
    Repository::open(repo)
        .expect("open")
        .status()
        .expect("status")
        .0
}

/// On the tag itself the distance is zero, and magit prints no count -
/// `(and (> count 0) ...)` is what drops it.
#[test]
fn on_the_tag_there_is_no_count() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["tag", "-a", "v1", "-m", "release one"]);

    let branch = branch_of(repo);
    let tag = branch.tag.expect("a current tag");
    assert_eq!(tag.tag, "v1");
    assert_eq!(tag.commits_since, 0);
    assert!(branch.next_tag.is_none(), "nothing tagged ahead of HEAD");
}

/// Three commits past it, the count magit shows in parentheses.
///
/// This is what `git describe --tags` cannot give: it answers
/// `v1-3-g<sha>`, which wagit put in the header verbatim.
#[test]
fn past_the_tag_the_distance_is_the_count() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["tag", "-a", "v1", "-m", "release one"]);
    for name in ["b.txt", "c.txt", "d.txt"] {
        commit(repo, name);
    }

    let tag = branch_of(repo).tag.expect("a current tag");
    assert_eq!((tag.tag.as_str(), tag.commits_since), ("v1", 3));
}

/// A tag whose own name contains dashes still parses, which is the case
/// `--long` exists to disambiguate: without it `git describe --tags`
/// answers a bare `v2-rc-1` on the tag and `v2-rc-1-1-g<sha>` off it, and
/// stripping *that* would have to guess where the name ends.
#[test]
fn a_dashed_tag_name_survives_the_strip() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["tag", "-a", "v2-rc-1", "-m", "rc"]);
    commit(repo, "b.txt");

    let tag = branch_of(repo).tag.expect("a current tag");
    assert_eq!((tag.tag.as_str(), tag.commits_since), ("v2-rc-1", 1));
}

/// Between two tags magit reports **both**, which is the `Tags:` line.
///
/// The next tag is `git describe --contains`, truncated at the first `^`
/// or `~` (`v2~1` here), and its count is the left side of
/// `rev-list --count --left-right <next>...HEAD` - commits in the tag that
/// are not in `HEAD`.
#[test]
fn between_two_tags_both_are_reported() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["tag", "-a", "v1", "-m", "r1"]);
    commit(repo, "b.txt");
    commit(repo, "c.txt");
    commit(repo, "d.txt");
    run(repo, &["tag", "-a", "v2", "-m", "r2"]);
    run(repo, &["checkout", "-q", "HEAD~1"]);

    let branch = branch_of(repo);
    let this = branch.tag.expect("a current tag");
    let next = branch.next_tag.expect("a tag ahead of HEAD");
    // **Deliberately unequal counts.** With both at 1 a mutation swapping
    // the two `TagDistance`s passes, which is a distance of one fixture
    // commit from being airtight.
    assert_eq!((this.tag.as_str(), this.commits_since), ("v1", 2));
    assert_eq!((next.tag.as_str(), next.commits_since), ("v2", 1));
}

/// With no tags at all the whole line is omitted - magit's
/// `(when (or this-tag next-tag) ...)`.
#[test]
fn without_tags_there_is_no_line() {
    let dir = init_repo();
    let branch = branch_of(dir.path());
    assert!(branch.tag.is_none());
    assert!(branch.next_tag.is_none());
}

/// The next tag is dropped when it *is* the current one.
///
/// `magit-get-next-tag`'s own `(unless (equal str (magit-get-current-tag
/// rev)) ...)`: standing on `v1`, `describe --contains` answers `v1`, and
/// reporting it as the next tag would print `Tags: v1, v1`.
#[test]
fn the_next_tag_is_not_the_current_one() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["tag", "-a", "v1", "-m", "r1"]);

    assert!(
        branch_of(repo).next_tag.is_none(),
        "`describe --contains` answers `v1` here, which is the current tag"
    );
}

/// None of the header's three reads reaches the `$` process buffer.
///
/// The line costs `describe --long --tags`, `describe --contains` and a
/// `rev-list --count`, and it is recomputed on **every** refresh - so a
/// buffer that recorded them would bury the command you opened `$` to
/// read, which is the whole reason `READ_ONLY` exists.
///
/// The between-two-tags fixture is what makes this non-vacuous: with no
/// tag at all `describe` fails and the `rev-list` never runs, and standing
/// *on* a tag the next-tag rule returns before it. Only here do all three
/// commands actually execute.
#[test]
fn the_headers_reads_are_probes_not_commands() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["tag", "-a", "v1", "-m", "r1"]);
    commit(repo, "b.txt");
    commit(repo, "c.txt");
    run(repo, &["tag", "-a", "v2", "-m", "r2"]);
    run(repo, &["checkout", "-q", "HEAD~1"]);

    let service = Repository::open(repo).expect("open");
    let branch = service.status().expect("status").0;
    // Both halves really did run, or the assertion below proves nothing.
    assert!(branch.tag.is_some() && branch.next_tag.is_some());

    let log = service.process_log();
    assert!(
        log.iter()
            .all(|e| !e.command.contains("describe") && !e.command.contains("rev-list")),
        "{log:?}"
    );
}

/// An **annotated** tag typed at a prompt reaches two more reads that
/// `rev_parse_single` + `find_commit` cannot resolve.
///
/// `d c` ("Show commit") and `X f`'s file picker both take free text -
/// `Match::NonEmpty`, not a picker over resolved shas - so a release tag
/// is an ordinary thing to type at either. #118 fixed the diff reads and
/// asserted in a doc comment that these two were fed already-resolved
/// shas; they are not.
///
/// `revision_files` is the worse of the two: its caller does
/// `unwrap_or_default()`, so the failure showed as an **empty file
/// picker** rather than an error.
#[test]
fn an_annotated_tag_can_be_typed_at_a_revision_prompt() {
    let dir = init_repo();
    let repo = dir.path();
    commit(repo, "b.txt");
    run(repo, &["tag", "-a", "v1", "-m", "release one"]);
    let service = Repository::open(repo).expect("open");

    let detail = service
        .commit_detail("v1", &wagit_domain::types::DiffArgs::default())
        .expect("`d c` on an annotated tag");
    assert!(
        detail.message.contains("b.txt"),
        "the tag's commit, not the tag object: {:?}",
        detail.message
    );

    let files = service
        .revision_files("v1")
        .expect("`X f` on an annotated tag");
    assert!(
        files.contains(&"b.txt".to_string()),
        "the picker lists the tag's own tree, not an empty list: {files:?}"
    );
}
