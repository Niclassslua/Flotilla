use super::*;

#[test]
fn verdict_and_attention_follow_the_same_fixture_result() {
    let now = Instant::now();
    for (fixture, verdict, stale, attention) in [
        (Fixture::Pending, Verdict::Running, false, false),
        (Fixture::Passing, Verdict::CommitPassing, false, false),
        (Fixture::Failing, Verdict::Failing, false, true),
        (Fixture::Stale, Verdict::Failing, true, true),
    ] {
        let snapshot = fixture.snapshot(now);
        assert_eq!(snapshot.verdict(), verdict);
        assert_eq!(snapshot.stale(), stale);
        assert_eq!(snapshot.needs_you(None, now), attention);
    }
}

#[test]
fn dismissal_and_fix_apply_to_one_commit() {
    let now = Instant::now();
    let mut snapshot = Fixture::Failing.snapshot(now);
    let status = snapshot.status().unwrap().clone();
    assert!(snapshot.needs_you(None, now));
    assert!(
        status
            .fix_prompt("feat/ci", |_| None)
            .unwrap()
            .contains("Linux build")
    );
    snapshot.start_fix(status.commit.clone(), now);
    assert!(!snapshot.needs_you(None, now));
    assert!(snapshot.needs_you(None, now + FIX_GRACE));
    snapshot.dismiss(&status.commit);
    assert!(!snapshot.needs_you(None, now + FIX_GRACE));
    snapshot.record_poll(
        Ok(Some(CiStatus {
            commit: "new-sha".into(),
            ..status
        })),
        now,
    );
    assert!(snapshot.needs_you(None, now));
}

#[test]
fn polling_distinguishes_running_settled_and_unreachable_github() {
    let now = Instant::now();
    let pending = Fixture::Pending.snapshot(now);
    assert!(pending.probe_due(now + TIP_INTERVAL));
    assert!(!pending.poll_due(now + TIP_INTERVAL));
    assert!(pending.poll_due(now + PENDING_INTERVAL));
    let mut settled = Fixture::Passing.snapshot(now);
    assert!(!settled.poll_due(now + PENDING_INTERVAL));
    assert!(settled.poll_due(now + SETTLED_INTERVAL));
    settled.record_poll(Err(PollProblem::Offline), now);
    assert!(settled.stale());
    assert_eq!(settled.verdict(), Verdict::CommitPassing);
    assert!(!settled.poll_due(now + SETTLED_INTERVAL));
    assert!(settled.poll_due(now + ERROR_INTERVAL));
}

#[test]
fn inherited_ci_is_hidden_until_the_session_owns_the_commit_or_has_a_pr() {
    let now = Instant::now();
    let mut snapshot = Fixture::Failing.snapshot(now);
    let mut tip = snapshot.tip.clone().unwrap();
    tip.pre_session_commits.insert(tip.sha.clone());
    snapshot.record_tip(Some(tip.clone()), now);
    assert!(snapshot.waiting_for_first_commit());
    assert_eq!(snapshot.verdict(), Verdict::NoChecks);
    assert!(!snapshot.needs_you(None, now));

    snapshot.show_before_first_commit = true;
    assert!(snapshot.needs_you(None, now));
    snapshot.show_before_first_commit = false;
    let mut status = snapshot.status.take().unwrap();
    status.pull_request = Some(PullRequest {
        number: 12,
        url: String::new(),
        draft: false,
        state: "OPEN".into(),
        review: String::new(),
        merge: String::new(),
    });
    snapshot.record_poll(Ok(Some(status.clone())), now);
    assert!(snapshot.needs_you(None, now));

    status.pull_request.as_mut().unwrap().state = "MERGED".into();
    snapshot.record_poll(Ok(Some(status)), now);
    assert!(!snapshot.needs_you(None, now));
    assert!(!snapshot.poll_due(now + ERROR_INTERVAL));
    tip.sha = "new-sha".into();
    snapshot.record_tip(Some(tip), now);
    assert!(snapshot.poll_due(now));
}

#[test]
fn optional_pr_failure_can_be_fixed_without_entering_needs_you() {
    let now = Instant::now();
    let mut snapshot = Fixture::Failing.snapshot(now);
    let mut status = snapshot.status().unwrap().clone();
    status.checks[0].required = Some(false);
    status.pull_request = Some(PullRequest {
        number: 12,
        url: String::new(),
        draft: false,
        state: "OPEN".into(),
        review: String::new(),
        merge: "UNSTABLE".into(),
    });
    snapshot.record_poll(Ok(Some(status)), now);
    assert_eq!(snapshot.verdict(), Verdict::ReadyToMerge);
    assert!(!snapshot.needs_you(None, now));
    assert!(
        snapshot
            .status()
            .unwrap()
            .fix_prompt("feature", |_| None)
            .unwrap()
            .contains("Linux build")
    );
}
