//! What the fetch and pull use cases *decide* - which options they build
//! for each row of magit's popups. What git then does with those options is
//! verified against a real repository and a real remote in
//! `wagit-git/tests/remote_usecases.rs`.

mod fake;

use fake::{Call, Recorder};
use wagit_domain::service::{
    FetchOptions, FetchTarget, PullOptions, PullTarget, PushOptions, SyncOps,
};
use wagit_domain::{fetch, pull};

/// Only `fetch`/`pull` are exercised here; `push` still needs a body since
/// `SyncOps` bundles all three (they're one popup family - `M` vs.
/// `P`/`f`/`F` - but one Rust trait, and stable Rust has no partial impl).
#[derive(Default)]
struct FakeService(Recorder);

impl FakeService {
    fn calls(&self) -> Vec<Call> {
        self.0.calls()
    }
}

impl SyncOps for FakeService {
    fn push(&self, _o: &PushOptions) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }

    fn fetch(&self, o: &FetchOptions) -> Result<(), wagit_domain::GitError> {
        let target = match o.target {
            FetchTarget::PushRemote => "push-remote".to_string(),
            FetchTarget::Upstream => "upstream".to_string(),
            FetchTarget::Explicit(t) => format!("explicit:{t}"),
            FetchTarget::AllRemotes => "all".to_string(),
        };
        self.0.record(Call::Fetch {
            prune: o.prune,
            tags: o.tags,
            force: o.force,
            target,
        });
        Ok(())
    }

    fn pull(&self, o: &PullOptions) -> Result<(), wagit_domain::GitError> {
        let target = match o.target {
            PullTarget::PushRemote => "push-remote".to_string(),
            PullTarget::Upstream => "upstream".to_string(),
            PullTarget::Explicit(t) => format!("explicit:{t}"),
        };
        self.0.record(Call::Pull {
            ff_only: o.ff_only,
            rebase: o.rebase,
            force: o.force,
            target,
        });
        Ok(())
    }
}

#[test]
fn each_fetch_row_names_its_own_target() {
    let service = FakeService::default();
    let switches = fetch::Switches::default();

    fetch::fetch_from_pushremote(&service, switches).unwrap();
    fetch::fetch_from_upstream(&service, switches).unwrap();
    fetch::fetch_other(&service, "origin", switches).unwrap();
    fetch::fetch_all(&service, switches).unwrap();

    let targets: Vec<String> = service
        .calls()
        .into_iter()
        .map(|c| match c {
            Call::Fetch { target, .. } => target,
            other => panic!("expected a fetch, got {other:?}"),
        })
        .collect();
    assert_eq!(
        targets,
        vec!["push-remote", "upstream", "explicit:origin", "all"]
    );
}

#[test]
fn fetch_switches_reach_the_port_unchanged() {
    let service = FakeService::default();
    fetch::fetch_from_upstream(
        &service,
        fetch::Switches {
            prune: true,
            tags: true,
            force: false,
        },
    )
    .unwrap();

    assert_eq!(
        service.calls(),
        vec![Call::Fetch {
            prune: true,
            tags: true,
            force: false,
            target: "upstream".into()
        }]
    );
}

/// The pull popup's `F` row says "remotes and prune", so it prunes whether
/// or not `-p` is toggled - the row's wording is the promise, not the
/// switch state.
#[test]
fn the_pull_popups_prune_row_prunes_regardless_of_the_switch() {
    let service = FakeService::default();

    fetch::fetch_all_pruning(&service, fetch::Switches::default(), false).unwrap();
    fetch::fetch_all_pruning(&service, fetch::Switches::default(), true).unwrap();

    assert_eq!(
        service.calls(),
        vec![
            Call::Fetch {
                prune: false,
                tags: false,
                force: false,
                target: "all".into()
            },
            Call::Fetch {
                prune: true,
                tags: false,
                force: false,
                target: "all".into()
            },
        ]
    );
}

#[test]
fn each_pull_row_names_its_own_target() {
    let service = FakeService::default();
    let switches = pull::Switches::default();

    pull::pull_from_pushremote(&service, switches).unwrap();
    pull::pull_from_upstream(&service, switches).unwrap();
    pull::pull_from(&service, "origin main", switches).unwrap();

    let targets: Vec<String> = service
        .calls()
        .into_iter()
        .map(|c| match c {
            Call::Pull { target, .. } => target,
            other => panic!("expected a pull, got {other:?}"),
        })
        .collect();
    assert_eq!(
        targets,
        vec!["push-remote", "upstream", "explicit:origin main"]
    );
}

/// `--ff-only` and `--rebase` contradict each other, and magit lets you
/// toggle both anyway. Passing both through keeps the complaint git's to
/// make rather than silently dropping one and doing something the switches
/// didn't ask for.
#[test]
fn pull_passes_contradictory_switches_through_rather_than_choosing() {
    let service = FakeService::default();
    pull::pull_from_upstream(
        &service,
        pull::Switches {
            ff_only: true,
            rebase: true,
            force: false,
        },
    )
    .unwrap();

    assert_eq!(
        service.calls(),
        vec![Call::Pull {
            ff_only: true,
            rebase: true,
            force: false,
            target: "upstream".into()
        }]
    );
}
