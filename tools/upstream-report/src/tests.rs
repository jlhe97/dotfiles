use super::*;

fn timestamp(value: &str) -> i64 {
    value.parse::<NaiveDate>().unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
}

fn message(id: &str, thread: &str, when: &str, subject: &str, body: &str) -> Message {
    parsed(id, thread, when, subject, body, "contributor@example.com", "")
}

fn parsed(id: &str, thread: &str, when: &str, subject: &str, body: &str, sender: &str, raw: &str) -> Message {
    Message::parse(
        &json!({"id": id, "timestamp": timestamp(when),
        "headers": {"From": sender, "Subject": subject},
        "body": [{"content-type": "text/plain", "content": body}]}),
        &["contributor@example.com".into()],
        thread,
        raw,
    )
    .unwrap()
}

fn reply(id: &str, when: &str, parent: &Message, body: &str) -> Message {
    parsed(
        id,
        &parent.thread,
        when,
        "Re: [PATCH] fix",
        body,
        "Reviewer <reviewer@example.com>",
        &format!("References: <{}>\n\n", parent.id),
    )
}

fn build(messages: &[Message], annotations: Value) -> Value {
    build_report(
        messages,
        &["contributor@example.com".into()],
        timestamp("2026-11-16"),
        timestamp("2026-11-30"),
        &annotations,
        &[],
        &[],
    )
}

#[test]
fn cover_and_parts_are_one_submission() {
    let messages = [
        message("cover", "a", "2026-11-23", "[PATCH v2 0/2] allocator fix", "change-id: stable-id"),
        message("part1", "a", "2026-11-23", "[PATCH v2 1/2] first", ""),
        message("part2", "a", "2026-11-23", "[PATCH v2 2/2] second", ""),
    ];
    let report = build(&messages, json!({}));
    assert_eq!(array(&report, "events").len(), 1);
    assert_eq!(report["series"][0]["revisions"][0]["received_parts"], 2);
    assert_eq!(report["events"][0]["title"], "allocator fix");
}

#[test]
fn feedback_on_older_submission_is_in_period() {
    let patch = message("old", "a", "2026-11-10", "[PATCH] fix", "change-id: stable-id");
    let response = reply("reply", "2026-11-25", &patch, "Please check locking.");
    let report = build(&[patch, response], json!({}));
    assert_eq!(array(&report, "events").len(), 1);
    assert_eq!(report["events"][0]["action"], "Received feedback");
    assert_eq!(report["series"][0]["latest_reply"], link("reply"));
}

#[test]
fn lore_links_join_pre_b4_revisions() {
    let old = message("old@example.com", "old-thread", "2026-08-10", "[PATCH v5] earlier title", "");
    let new = message(
        "new",
        "new-thread",
        "2026-09-10",
        "[PATCH v7] new title",
        "v5: https://lore.kernel.org/all/old@example.com/\nchange-id: stable-id",
    );
    let applied = reply("applied", "2026-09-15", &new, "This series was applied to netdev/net-next.git (main)");
    let report = build_report(
        &[old, new, applied],
        &["contributor@example.com".into()],
        timestamp("2026-09-14"),
        timestamp("2026-09-28"),
        &json!({}),
        &[],
        &[],
    );
    assert_eq!(array(&report, "series").len(), 1);
    assert_eq!(report["series"][0]["state"], "application-reported");
    assert!(!render(&report, &[]).contains("earlier title"));
}

#[test]
fn historical_report_excludes_future_revision() {
    let report = build(
        &[
            message("v1", "a", "2026-11-20", "[PATCH] fix", "change-id: stable-id"),
            message("v2", "b", "2026-11-30", "[PATCH v2] fix", "change-id: stable-id"),
        ],
        json!({}),
    );
    assert_eq!(report["series"][0]["latest_version"], 1);
    assert_eq!(array(&report, "events").len(), 1);
}

#[test]
fn older_application_cannot_close_new_version() {
    let old = message("v1", "a", "2026-11-20", "[PATCH] fix", "change-id: stable-id");
    let new = message("v2", "a", "2026-11-24", "[PATCH v2] fix", "change-id: stable-id");
    let applied = reply("old-applied", "2026-11-25", &old, "Applied, thanks!");
    let report = build(&[old, new, applied], json!({}));
    assert_eq!(report["series"][0]["latest_version"], 2);
    assert_eq!(report["series"][0]["state"], "awaiting-response");
}

#[test]
fn quoted_trailers_are_not_evidence() {
    let patch = message("patch", "a", "2026-11-20", "[PATCH] fix", "change-id: stable-id");
    let response = reply("reply", "2026-11-21", &patch, "> Applied, thanks!\nWhat does this mean?");
    let own = message(
        "own",
        "a",
        "2026-11-22",
        "Re: [PATCH] fix",
        "> Reviewed-by: Contributor <contributor@example.com>\nI will check.",
    );
    let report = build(&[patch, response, own], json!({}));
    assert_eq!(report["series"][0]["state"], "feedback-received");
    assert_eq!(report["events"][2]["action"], "Commented");
}

#[test]
fn reviews_and_discussion_updates_are_reported() {
    let patch = parsed("other", "a", "2026-11-17", "[PATCH] other fix", "", "author@example.com", "");
    let review = message(
        "review",
        "a",
        "2026-11-18",
        "Re: [PATCH] other fix",
        "Reviewed-by: Contributor <contributor@example.com>",
    );
    let response = reply("response", "2026-11-19", &review, "Thanks for reviewing.");
    let report = build(&[patch, review, response], json!({}));
    assert_eq!(array(&report, "events").len(), 2);
    assert_eq!(report["events"][0]["action"], "Reviewed");
    assert_eq!(report["events"][1]["action"], "Discussion update");
}

#[test]
fn partial_application_keeps_remaining_parts_outstanding() {
    let cover = message("cover", "a", "2026-11-20", "[PATCH 0/2] fix", "change-id: stable-id");
    let part = message("part", "a", "2026-11-20", "[PATCH 1/2] first", "");
    let mut applied = reply("applied", "2026-11-21", &part, "Applied, thanks!\n[1/2] first\ncommit: abcdef012345");
    applied.references.push(cover.id.clone());
    let report = build(&[cover, part, applied], json!({}));
    assert_eq!(report["series"][0]["state"], "partial-application-reported");
    assert!(render(&report, &[]).contains("1/2 patch parts"));
}

#[test]
fn closure_survives_thread_id_changes() {
    let mut patch = message("patch@example.com", "old-id", "2026-11-20", "[PATCH] fix", "");
    let before = build(&[patch.clone()], json!({}));
    let key = text(&before["series"][0], "key");
    patch.thread = "new-id".into();
    let report = build(&[patch], json!({key: {"state": "closed"}}));
    assert_eq!(report["series"][0]["key"], key);
    assert_eq!(report["series"][0]["state"], "closed");
    assert_eq!(report["events"][0]["action"], "Submitted");
    assert!(!render(&report, &[]).split("## Outstanding contributions").nth(1).unwrap().contains("[fix]"));
}

#[test]
fn display_names_do_not_establish_authorship() {
    for sender in
        ["\"contributor@example.com\" <other@example.com>", "\"Name <contributor@example.com>\" <other@example.com>"]
    {
        assert!(!parsed("other", "a", "2026-11-20", "[PATCH] fix", "", sender, "").own);
    }
}

#[test]
fn invalid_application_positions_cannot_close_a_series() {
    for body in ["Applied, thanks!\n[0/2] cover\n[1/2] first", "Applied, thanks!\n[1/3] first\n[2/3] second"] {
        let cover = message("cover", "a", "2026-11-20", "[PATCH 0/2] fix", "change-id: stable-id");
        let response = reply("notice", "2026-11-21", &cover, body);
        let report = build(&[cover, response], json!({}));
        assert_eq!(report["series"][0]["state"], "partial-application-reported");
    }
}

#[test]
fn malformed_patch_counters_return_errors() {
    for subject in ["[PATCH 4294967296/2] fix", "[PATCH ١/٢] fix", "[PATCH 0/0] fix", "[PATCH 3/2] fix"] {
        let item = json!({"id":"bad", "timestamp":timestamp("2026-11-23"),
                          "headers":{"From":"contributor@example.com", "Subject":subject}});
        assert!(Message::parse(&item, &["contributor@example.com".into()], "a", "").is_err());
    }
}

#[test]
fn matching_subjects_do_not_join_unrelated_series() {
    let report = build(
        &[
            message("first", "a", "2026-11-20", "[PATCH] fix", "change-id: first-series"),
            message("second", "b", "2026-11-21", "[PATCH v2] fix", "change-id: second-series"),
        ],
        json!({}),
    );
    assert_eq!(array(&report, "series").len(), 2);
    assert_eq!(array(&report, "events").len(), 2);
}

#[test]
fn same_thread_resend_is_reported_as_a_new_submission() {
    let old = message("old", "a", "2026-11-10", "[PATCH] fix", "change-id: stable-id");
    let mut resend = message("resend", "a", "2026-11-23", "[PATCH RESEND] fix", "change-id: stable-id");
    resend.references.push(old.id.clone());
    let report = build(&[old, resend], json!({}));
    assert_eq!(array(&report, "series").len(), 1);
    assert_eq!(array(&report["series"][0], "revisions").len(), 2);
    assert_eq!(report["series"][0]["url"], link("resend"));
    assert_eq!(report["events"][0]["action"], "Resubmitted");
}

#[test]
fn repeated_multi_patch_covers_keep_their_own_parts() {
    let old = message("old", "a", "2026-11-10", "[PATCH 0/2] fix", "change-id: stable-id");
    let old_part = message("old-part", "a", "2026-11-10", "[PATCH 1/2] first", "");
    let cover = message("new", "a", "2026-11-23", "[PATCH RESEND 0/2] fix", "change-id: stable-id");
    let mut first = message("new-first", "a", "2026-11-23", "[PATCH RESEND 1/2] first", "");
    first.references = vec![old.id.clone(), cover.id.clone()];
    let mut second = message("new-second", "a", "2026-11-23", "[PATCH RESEND 2/2] second", "");
    second.references = vec![old.id.clone(), cover.id.clone(), first.id.clone()];
    let report = build(&[old, old_part, cover, first, second], json!({}));
    assert_eq!(array(&report["series"][0], "revisions").len(), 2);
    assert_eq!(report["series"][0]["revisions"][1]["received_parts"], 2);
    assert_eq!(report["events"][0]["action"], "Resubmitted");
}
