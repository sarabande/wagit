//! The top-level keybinding table - one entry per action `event_loop`
//! used to hand-dispatch via a string match.

use crate::transient::{Flow, KeymapAction};
use wagit_domain::GitError;

use crate::app::App;

pub const KEYMAP_ACTIONS: &[KeymapAction<App, GitError>] = &[
    // Navigation
    KeymapAction {
        name: "move_next_section",
        help: Some("Move to next section"),
        handler: |app| {
            app.move_next();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_prev_section",
        help: Some("Move to previous section"),
        handler: |app| {
            app.move_prev();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_next_hunk",
        help: Some("Move to next sibling section"),
        handler: |app| {
            app.move_sibling(true);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_prev_hunk",
        help: Some("Move to previous sibling section"),
        handler: |app| {
            app.move_sibling(false);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_parent",
        help: Some("Move to parent section"),
        handler: |app| {
            app.move_parent();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "toggle",
        help: Some("Toggle section at point"),
        handler: |app| app.toggle().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "toggle_all",
        help: Some("Toggle all sections"),
        handler: |app| {
            app.toggle_all();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "show_level_1",
        help: Some("Show all sections on first level"),
        handler: |app| {
            app.show_level(1);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "show_level_2",
        help: Some("Show all sections up to second level"),
        handler: |app| {
            app.show_level(2);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "show_level_3",
        help: Some("Show all sections up to third level"),
        handler: |app| {
            app.show_level(3);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "show_level_4",
        help: Some("Show all sections up to fourth level"),
        handler: |app| {
            app.show_level(4);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "worktree_popup",
        help: Some("Worktree"),
        handler: |app| {
            app.open_worktree_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "visit",
        help: Some("Visit thing at point"),
        handler: |app| app.visit().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "bisect_popup",
        help: Some("Bisect..."),
        handler: |app| {
            app.open_bisect_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "patch_popup",
        help: Some("Format patches..."),
        handler: |app| {
            app.open_patch_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "am_popup",
        help: Some("Apply patches..."),
        handler: |app| {
            app.open_am_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "subtree_popup",
        help: Some("Subtree..."),
        handler: |app| {
            app.open_subtree_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "submodule_popup",
        help: Some("Submodule..."),
        handler: |app| {
            app.open_submodule_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "notes_popup",
        help: Some("Notes..."),
        handler: |app| {
            app.open_notes_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "cherry_buffer",
        help: Some("Cherries..."),
        handler: |app| {
            app.open_cherry_prompt();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "clone_popup",
        help: Some("Clone a repository..."),
        handler: |app| {
            app.open_clone_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "init_repository",
        help: Some("Init a repository..."),
        handler: |app| {
            app.open_init_prompt();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "show_refs_popup",
        help: Some("Show refs..."),
        handler: |app| {
            app.open_show_refs_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "gitignore_popup",
        help: Some("Ignore file or pattern..."),
        handler: |app| {
            app.open_gitignore_transient();
            Ok(Flow::Continue)
        },
    },
    // `D` is `magit-diff-refresh`, bound in the diff buffer only for the
    // same reason `L` is bound in the log buffer only.
    KeymapAction {
        name: "diff_refresh_popup",
        help: Some("Change diff arguments..."),
        handler: |app| {
            app.open_diff_refresh();
            Ok(Flow::Continue)
        },
    },
    // `L` is `magit-log-refresh`, and wagit binds it in the log buffer
    // only - see `App::open_log_refresh` for why the status half is absent.
    KeymapAction {
        name: "log_refresh_popup",
        help: Some("Change log arguments..."),
        handler: |app| {
            app.open_log_refresh();
            Ok(Flow::Continue)
        },
    },
    // `j` is `magit-status-jump` in `magit-status-mode-map` only: the log
    // buffer binds it to `magit-log-move-to-revision` and the base
    // `magit-mode-map` to `magit-status-quick`, both different commands
    // wagit doesn't have. So it opens the popup in status and does nothing
    // elsewhere, rather than approximating either.
    KeymapAction {
        name: "jump_popup",
        help: Some("Jump to section..."),
        handler: |app| {
            app.open_jump_transient();
            Ok(Flow::Continue)
        },
    },
    // Plain line/page scrolling - intentionally left out of the Help modal
    // (assumed obvious, matches the arrow/pageup-down keys themselves).
    KeymapAction {
        name: "move_next_line",
        help: None,
        handler: |app| {
            app.move_line(true);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_prev_line",
        help: None,
        handler: |app| {
            app.move_line(false);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_next_page",
        help: None,
        handler: |app| {
            app.move_page(true);
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "move_prev_page",
        help: None,
        handler: |app| {
            app.move_page(false);
            Ok(Flow::Continue)
        },
    },
    // Editing
    KeymapAction {
        name: "stage",
        help: Some("Stage"),
        handler: |app| app.stage().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "unstage",
        help: Some("Unstage"),
        handler: |app| app.unstage().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "stage_all",
        help: Some("Stage all modified files"),
        handler: |app| app.stage_all().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "unstage_all",
        help: Some("Unstage everything"),
        handler: |app| app.unstage_all().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "discard",
        help: Some("Discard"),
        handler: |app| app.discard().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "apply",
        help: Some("Apply"),
        handler: |app| app.apply().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "reverse",
        help: Some("Reverse"),
        handler: |app| app.reverse().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "untrack",
        help: Some("Untrack"),
        handler: |app| app.untrack().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "reset_quickly",
        help: Some("Reset quickly..."),
        handler: |app| {
            app.open_reset_quickly_prompt();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "rename",
        help: Some("Rename..."),
        handler: |app| {
            app.open_rename_prompt();
            Ok(Flow::Continue)
        },
    },
    // Popups
    KeymapAction {
        name: "commit_popup",
        help: Some("Commit..."),
        handler: |app| {
            app.open_commit_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "stash_popup",
        help: Some("Stash..."),
        handler: |app| {
            app.open_stash_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "push_popup",
        help: Some("Push..."),
        handler: |app| {
            app.open_push_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "fetch_popup",
        help: Some("Fetch..."),
        handler: |app| {
            app.open_fetch_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "pull_popup",
        help: Some("Pull..."),
        handler: |app| {
            app.open_pull_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "merge_popup",
        help: Some("Merge..."),
        handler: |app| {
            app.open_merge_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "diff_popup",
        help: Some("Diff..."),
        handler: |app| {
            app.open_diff_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "reset_popup",
        help: Some("Reset..."),
        handler: |app| {
            app.open_reset_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "tag_popup",
        help: Some("Tag..."),
        handler: |app| {
            app.open_tag_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "remote_popup",
        help: Some("Remote..."),
        handler: |app| {
            app.open_remote_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "run_popup",
        help: Some("Run..."),
        handler: |app| {
            app.open_run_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "rebase_popup",
        help: Some("Rebase..."),
        handler: |app| {
            app.open_rebase_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "cherry_pick_popup",
        help: Some("Apply..."),
        handler: |app| {
            app.open_cherry_pick_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "revert_popup",
        help: Some("Revert..."),
        handler: |app| {
            app.open_revert_transient();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "branch_popup",
        help: Some("Branch..."),
        handler: |app| {
            app.open_branch_transient();
            Ok(Flow::Continue)
        },
    },
    // Other
    KeymapAction {
        name: "refresh",
        help: Some("Refresh buffer"),
        handler: |app| app.refresh().map(|_| Flow::Continue),
    },
    // `magit-refresh-all`, bound beside `g` in `magit-mode-map` itself -
    // read from the source, not inferred from a layout dump, which never
    // shows it because it is not a transient row. So it applies in every
    // buffer, exactly as `g` does, rather than being gated to the status
    // buffer.
    KeymapAction {
        name: "refresh_all",
        help: Some("Refresh all buffers"),
        handler: |app| app.refresh_all().map(|_| Flow::Continue),
    },
    KeymapAction {
        name: "log_popup",
        help: Some("Show recent commit log"),
        handler: |app| {
            app.open_log_menu();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "process_buffer",
        help: Some("Show the process log"),
        handler: |app| {
            app.open_process_buffer();
            Ok(Flow::Continue)
        },
    },
    KeymapAction {
        name: "help",
        help: Some("Show this help"),
        handler: |app| {
            app.open_help();
            Ok(Flow::Continue)
        },
    },
    // Magit's `q` buries the current buffer: from the log that means back
    // to status, from status it means leaving.
    KeymapAction {
        name: "quit",
        help: Some("Quit"),
        handler: |app| Ok(app.bury()),
    },
];
