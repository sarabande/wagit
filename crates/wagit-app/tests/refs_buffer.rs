//! The refs buffer (magit's `magit-refs-mode`), and the `y` popup that
//! opens it - driven through `App` and asserted on `view()`, which is the
//! whole of the session's contract.

mod support;

use support::{init_repo, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::{Node, RefFocus};
use wagit_view::{Header, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// Magit heads the refs buffer with the ref everything is compared
/// against - `magit-set-header-line-format` over
/// `magit-buffer-refs-upstream`.
fn header(app: &App) -> Option<String> {
    match app.view().header {
        Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

fn section_titles(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::SectionHeader { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect()
}

fn ref_names(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Ref { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// Which row wears the focus marker, and which glyph: `@` when the buffer
/// is compared against HEAD, `*` when it names a ref.
fn focused_ref(app: &App) -> Option<(String, bool)> {
    app.nodes().iter().find_map(|node| match node {
        Node::Ref {
            name,
            focus: RefFocus::Marked { head },
            ..
        } => Some((name.clone(), *head)),
        _ => None,
    })
}

/// Each ref row's focus column, reduced to something readable.
fn focus_cells(app: &App) -> Vec<(String, String)> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Ref { name, focus, .. } => Some((
                name.clone(),
                match focus {
                    RefFocus::Marked { .. } => "marked".to_string(),
                    RefFocus::Count { ahead, behind } => format!("{ahead}/{behind}"),
                    RefFocus::Blank => "blank".to_string(),
                },
            )),
            _ => None,
        })
        .collect()
}

fn switch_is_on(app: &App, chord: &str) -> bool {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => switches
            .iter()
            .any(|s| s.chord == chord && (s.on || s.value.is_some())),
        _ => false,
    }
}

fn cherry_summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Cherry { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

fn transient_rows(app: &App) -> Vec<(String, bool)> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|(key, _, enabled)| (key.to_string(), enabled))
            .collect(),
        _ => Vec::new(),
    }
}

/// Magit's rows and its six switches, in its own order.
///
/// **`r` is listed only in a refs buffer** - `:if-derived
/// 'magit-refs-mode` sits on `magit-refs-set-show-commit-count` itself, so
/// a layout dump (which filters by `:level` and nothing else) shows it
/// unconditionally and the source does not.
#[test]
fn the_show_refs_popup_lists_magits_rows_and_hides_r_outside_the_refs_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));

    assert_eq!(
        transient_rows(&app),
        vec![
            ("y".to_string(), true),
            ("c".to_string(), true),
            ("o".to_string(), true),
        ],
        "opened from the status buffer, `r` is absent rather than dim"
    );

    let switches = match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => switches
            .into_iter()
            .map(|s| (s.chord.to_string(), s.supported))
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    assert_eq!(
        switches,
        vec![
            ("-c".to_string(), true),
            ("-M".to_string(), true),
            ("-m".to_string(), true),
            ("-N".to_string(), true),
            ("-n".to_string(), true),
            ("-s".to_string(), true),
        ],
        "all six run - they are reachability predicates the gix read answers"
    );

    // Reopened over the refs buffer, `r` appears - and runs.
    app.handle_key(Key::new(wagit_app::KeyCode::Esc));
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    assert_eq!(transient_rows(&app).last(), Some(&("r".to_string(), true)));
}

/// `r` is `magit-refs-set-show-commit-count`: a three-answer
/// `magit-read-char-case`, then a refresh. Each ref is counted against the
/// ref the buffer was opened on, and the focus column widens to
/// `magit-refs-focus-column-width` to hold the counts.
#[test]
fn r_turns_on_the_focus_columns_commit_counts() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("t.txt"), "t\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["tag", "v1"]);
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));

    assert!(
        app.nodes().iter().all(|n| !matches!(
            n,
            Node::Ref {
                focus: RefFocus::Count { .. },
                ..
            }
        )),
        "counts are off until asked for - magit ships the option nil"
    );

    // `y r`, then `b` for branches only.
    app.handle_key(key('y'));
    app.handle_key(key('r'));
    app.handle_key(key('b'));

    assert_eq!(
        focus_cells(&app),
        vec![
            ("main".to_string(), "marked".to_string()),
            ("topic".to_string(), "1/0".to_string()),
            ("v1".to_string(), "blank".to_string()),
        ],
        "topic is one ahead of HEAD; `branches only` leaves the tag uncounted"
    );

    // `n` means "nothing" here, not "cancel" - it is one of the offered
    // answers, and an offered answer wins over the confirm modal's own
    // cancel keys.
    app.handle_key(key('y'));
    app.handle_key(key('r'));
    app.handle_key(key('n'));
    assert!(app.nodes().iter().all(|n| !matches!(
        n,
        Node::Ref {
            focus: RefFocus::Count { .. },
            ..
        }
    )));

    // `a` counts tags too.
    app.handle_key(key('y'));
    app.handle_key(key('r'));
    app.handle_key(key('a'));
    assert_eq!(
        focus_cells(&app).last(),
        Some(&("v1".to_string(), "0/0".to_string()))
    );
}

/// The verbosity is buffer state and survives a re-read, the way magit's
/// buffer-local `magit-refs-show-commit-count` survives `magit-refresh`.
#[test]
fn the_count_verbosity_survives_a_refresh() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    app.handle_key(key('r'));
    app.handle_key(key('a'));

    run(repo.path(), &["branch", "later"]);
    app.handle_key(key('g'));

    assert_eq!(
        focus_cells(&app),
        vec![
            ("later".to_string(), "0/0".to_string()),
            ("main".to_string(), "marked".to_string()),
        ]
    );
}

/// `y y` opens the buffer compared against HEAD, which is the one row
/// magit reaches from the popup's own key.
#[test]
fn y_y_opens_the_refs_buffer_headed_by_the_ref_it_compares_against() {
    let repo = init_repo();
    run(repo.path(), &["branch", "topic"]);
    run(repo.path(), &["tag", "v0.1.0"]);
    let mut app = new_app(repo.path());

    app.handle_key(key('y'));
    app.handle_key(key('y'));

    assert_eq!(header(&app).as_deref(), Some("HEAD"));
    assert_eq!(
        section_titles(&app),
        vec!["Branches (2)".to_string(), "Tags (1)".to_string()],
        "no remote is configured, so magit inserts no remote section"
    );
    assert_eq!(
        ref_names(&app),
        vec![
            "main".to_string(),
            "topic".to_string(),
            "v0.1.0".to_string()
        ]
    );
    // Comparing against HEAD marks the checked-out branch, with `@`.
    assert_eq!(focused_ref(&app), Some(("main".to_string(), true)));
}

/// `y c` compares against the current branch rather than HEAD. With that
/// branch checked out the two mark the same row, and the difference is in
/// the header - which is exactly what magit's own header line shows.
#[test]
fn y_c_compares_against_the_current_branch_by_name() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.handle_key(key('y'));
    app.handle_key(key('c'));

    assert_eq!(header(&app).as_deref(), Some("main"));
    // A *named* focus is magit's `*`, not `@` - the glyph says which of
    // the two comparisons the buffer is making.
    assert_eq!(focused_ref(&app), Some(("main".to_string(), false)));
}

/// `q` is `magit-mode-bury-buffer` here as everywhere: back to status.
#[test]
fn q_buries_the_refs_buffer_back_to_status() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    assert_eq!(header(&app).as_deref(), Some("HEAD"));

    app.handle_key(key('q'));

    assert!(
        matches!(app.view().header, Header::Status(_)),
        "q returns to the status buffer"
    );
}

/// `RET` on a branch row is `magit-visit-ref`, which with
/// `magit-visit-ref-behavior` at its default `nil` falls straight through
/// to `magit-show-commit` - so it opens the revision buffer, not a
/// checkout.
#[test]
fn ret_on_a_ref_row_opens_that_commit_in_the_revision_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));

    // Down onto the first ref row - the buffer opens on its section header.
    app.handle_key(key('n'));
    assert!(matches!(app.focused_node(), Some(Node::Ref { .. })));
    app.handle_key(Key::new(wagit_app::KeyCode::Enter));

    let Header::Revision { sha, .. } = app.view().header else {
        panic!("RET on a ref opens the revision buffer");
    };
    assert!(!sha.is_empty());
}

/// `g` re-runs the read against the focus the buffer already holds, so a
/// branch created since it opened turns up without re-opening it. That is
/// what keeping the focus *on the buffer* buys - the same split a diff
/// buffer makes between its query and its answer.
#[test]
fn g_re_reads_the_refs_against_the_focus_the_buffer_holds() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('c'));
    assert_eq!(ref_names(&app), vec!["main".to_string()]);

    run(repo.path(), &["branch", "later"]);
    app.handle_key(key('g'));

    assert_eq!(
        ref_names(&app),
        vec!["later".to_string(), "main".to_string()]
    );
    assert_eq!(
        header(&app).as_deref(),
        Some("main"),
        "the refresh keeps the focus the buffer was opened with"
    );
}

/// Every remote gets its own section, and they fold independently -
/// `SectionKind::RemoteBranches` carries which one it is for exactly this
/// reason.
#[test]
fn each_remote_gets_its_own_section() {
    let repo = init_repo();
    let origin = tempfile::TempDir::new().expect("temp dir");
    let mirror = tempfile::TempDir::new().expect("temp dir");
    for bare in [&origin, &mirror] {
        run(bare.path(), &["init", "-q", "--bare", "-b", "main"]);
    }
    let origin_url = origin.path().to_str().expect("utf-8 path");
    let mirror_url = mirror.path().to_str().expect("utf-8 path");
    run(repo.path(), &["remote", "add", "origin", origin_url]);
    run(repo.path(), &["remote", "add", "mirror", mirror_url]);
    run(repo.path(), &["push", "-q", "origin", "main"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));

    assert_eq!(
        section_titles(&app),
        vec![
            "Branches (1)".to_string(),
            format!("Remote mirror ({mirror_url}):"),
            format!("Remote origin ({origin_url}) (1)"),
        ],
        "a remote with nothing fetched keeps magit's colon instead of a count"
    );
}

/// `TAB` on a ref row reveals its cherry commits - the commits that ref
/// has and the buffer's focus does not. Magit opens those sections
/// *hidden* (`magit-insert-section (branch branch t)`), so the row starts
/// as a bare line and `TAB` is what fills it.
#[test]
fn tab_on_a_ref_reveals_its_cherry_commits() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    for n in ["one", "two"] {
        std::fs::write(repo.path().join(format!("{n}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-q", "-m", n]);
    }
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    assert_eq!(
        cherry_summaries(&app),
        Vec::<String>::new(),
        "starts folded"
    );

    // n onto `main`, n again onto `topic`, then TAB.
    app.handle_key(key('n'));
    app.handle_key(key('n'));
    app.handle_key(Key::new(wagit_app::KeyCode::Tab));

    assert_eq!(
        cherry_summaries(&app),
        vec!["two".to_string(), "one".to_string()],
        "newest first, as magit reverses git's output"
    );

    // And `TAB` again folds it away - the rows go, the cache stays.
    app.handle_key(Key::new(wagit_app::KeyCode::Tab));
    assert_eq!(cherry_summaries(&app), Vec::<String>::new());
}

/// A cherry is a `commit` section in magit like any other, so `n` stops on
/// it and `RET` shows it.
#[test]
fn a_cherry_row_is_a_navigable_commit() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("t.txt"), "t\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "a topic commit"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    app.handle_key(key('n'));
    app.handle_key(key('n'));
    app.handle_key(Key::new(wagit_app::KeyCode::Tab));

    // `n` steps from the ref row onto its cherry.
    app.handle_key(key('n'));
    assert!(matches!(app.focused_node(), Some(Node::Cherry { .. })));

    app.handle_key(Key::new(wagit_app::KeyCode::Enter));
    let Header::Revision { sha, .. } = app.view().header else {
        panic!("RET on a cherry opens the revision buffer");
    };
    assert!(!sha.is_empty());
}

/// The detached-HEAD pseudo-row is not a ref, so there is nothing to fold
/// and nothing to read cherries for. `TAB` there does nothing rather than
/// asking git about a ref that does not exist.
#[test]
fn tab_on_the_detached_head_row_does_nothing() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--detach", "HEAD"]);
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    app.handle_key(key('n'));

    let before = app.nodes().len();
    app.handle_key(Key::new(wagit_app::KeyCode::Tab));
    assert_eq!(app.nodes().len(), before);
}

/// `-m` (`--merged`, against HEAD) filters the listing down to refs
/// already merged in. The switch is toggled with its chord, exactly as
/// every other transient switch is.
#[test]
fn the_merged_switch_filters_the_listing() {
    let repo = init_repo();
    run(repo.path(), &["branch", "merged-already"]);
    run(repo.path(), &["checkout", "-q", "-b", "ahead"]);
    std::fs::write(repo.path().join("a.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "not merged"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    assert_eq!(
        ref_names(&app),
        vec![
            "ahead".to_string(),
            "main".to_string(),
            "merged-already".to_string()
        ]
    );

    app.handle_key(key('y'));
    app.handle_key(key('-'));
    app.handle_key(key('m'));
    app.handle_key(key('y'));

    assert_eq!(
        ref_names(&app),
        vec!["main".to_string(), "merged-already".to_string()],
        "`ahead` has a commit HEAD does not"
    );

    // And `-n` is its complement.
    app.handle_key(key('y'));
    app.handle_key(key('-'));
    app.handle_key(key('m'));
    app.handle_key(key('-'));
    app.handle_key(key('n'));
    app.handle_key(key('y'));
    assert_eq!(ref_names(&app), vec!["ahead".to_string()]);
}

/// `y` reopened from the refs buffer arrives holding that buffer's own
/// arguments - magit's `magit-show-refs-arguments`, whose second branch
/// returns `magit-buffer-refs-args` when the major mode is
/// `magit-refs-mode`. Opened from the status buffer it does not.
#[test]
fn the_popup_reopens_holding_the_buffers_own_arguments() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('-'));
    app.handle_key(key('m'));
    app.handle_key(key('y'));

    app.handle_key(key('y'));
    assert!(
        switch_is_on(&app, "-m"),
        "reopened over the refs buffer, `-m` is still set"
    );

    // Back to status, and the popup opens clean again.
    app.handle_key(Key::new(wagit_app::KeyCode::Esc));
    app.handle_key(key('q'));
    app.handle_key(key('y'));
    assert!(!switch_is_on(&app, "-m"));
}

/// `-s --sort=` is a value option: the chord opens the editor, and what is
/// typed reorders the listing. Magit reads it with a completing-read over
/// four keys that does not require a match, so a free-text editor is the
/// same primitive minus the completion.
#[test]
fn the_sort_switch_reorders_the_listing_by_commit_date() {
    let repo = init_repo();
    // Three branches whose tips are one second apart, so date order and
    // refname order genuinely differ.
    for (name, message) in [("zulu", "first"), ("alpha", "second")] {
        run(repo.path(), &["checkout", "-q", "-b", name]);
        std::fs::write(repo.path().join(format!("{name}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(
            repo.path(),
            &[
                "-c",
                "user.name=T",
                "commit",
                "-q",
                "-m",
                message,
                "--date",
                if name == "zulu" {
                    "2020-01-01T00:00:00"
                } else {
                    "2021-01-01T00:00:00"
                },
            ],
        );
    }
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('y'));
    app.handle_key(key('y'));
    assert_eq!(
        ref_names(&app),
        vec!["alpha".to_string(), "main".to_string(), "zulu".to_string()],
        "refname order is for-each-ref's own default"
    );

    app.handle_key(key('y'));
    app.handle_key(key('-'));
    app.handle_key(key('s'));
    for c in "authordate".chars() {
        app.handle_key(key(c));
    }
    app.handle_key(Key::new(wagit_app::KeyCode::Enter));
    app.handle_key(key('y'));

    // Cross-checked against `git for-each-ref --sort=authordate` on the
    // same shape: zulu 2020, alpha 2021, then main - whose initial commit
    // was authored just now and so is the newest of the three.
    assert_eq!(
        ref_names(&app),
        vec!["zulu".to_string(), "alpha".to_string(), "main".to_string()],
        "oldest author date first"
    );

    // The editor reopens *prefilled* with the value already set, as
    // transient does - so switching to the descending key means clearing
    // it first rather than typing over it.
    app.handle_key(key('y'));
    app.handle_key(key('-'));
    app.handle_key(key('s'));
    for _ in 0.."authordate".len() {
        app.handle_key(Key::new(wagit_app::KeyCode::Backspace));
    }
    for c in "-authordate".chars() {
        app.handle_key(key(c));
    }
    app.handle_key(Key::new(wagit_app::KeyCode::Enter));
    app.handle_key(key('y'));
    assert_eq!(
        ref_names(&app),
        vec!["main".to_string(), "alpha".to_string(), "zulu".to_string()]
    );
}
