use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct Store(PathBuf);

impl Store {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "upstream-test-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        for directory in ["mail/new", "mail/cur", "mail/tmp", "git"] {
            fs::create_dir_all(path.join(directory)).unwrap();
        }
        fs::write(path.join("notmuch-config"), format!(
            "[database]\npath={}\n[user]\nname=Contributor\nprimary_email=contributor@example.com\nother_email=alias@example.com\n[new]\ntags=unread;inbox;\n",
            path.join("mail").display())).unwrap();
        Self(path)
    }

    fn command(&self, name: &str) -> Command {
        let mut command = Command::new(name);
        command.env("NOTMUCH_CONFIG", self.0.join("notmuch-config")).env_remove("NOTMUCH_DATABASE");
        command
    }

    fn run(&self, name: &str, args: &[&str]) -> Output {
        let output = self.command(name).args(args).output().unwrap();
        assert!(output.status.success(), "{name}: {}", String::from_utf8_lossy(&output.stderr));
        output
    }

    fn mail(&self, id: &str, date: &str, sender: &str, subject: &str, extra: &str, body: &str) {
        fs::write(self.0.join("mail/new").join(id), format!(
            "Message-ID: <{id}@example.com>\nDate: {date}\nFrom: {sender}\nTo: kernel@example.com\nSubject: {subject}\n{extra}\n{body}\n"
        )).unwrap();
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fs::read_dir(self.0.join("mail/new"))
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect()
    }

    fn cli(&self) -> Command {
        let mut command = self.command(env!("CARGO_BIN_EXE_upstream-report"));
        command
            .args(["--since", "2026-11-16", "--until", "2026-11-30", "--config"])
            .arg(self.0.join("config.json"))
            .arg("--output-dir")
            .arg(self.0.join("output"))
            .arg("--views")
            .arg("views.rc")
            .current_dir(&self.0);
        command
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn real_mailbox_reports_revisions_reviews_and_boundaries() {
    let store = Store::new();
    let owner = "Contributor <contributor@example.com>";
    store.mail("old", "Tue, 10 Nov 2026 12:00:00 +0000", owner, "[PATCH 0/2] earlier fix", "", "change-id: stable-id");
    for (id, date) in [("before", "Sun, 15 Nov 2026 12:00:00 +0000"), ("start", "Mon, 16 Nov 2026 00:00:00 +0000")] {
        store.mail(
            id,
            date,
            owner,
            "Re: [PATCH 0/2] earlier fix",
            "References: <old@example.com>\n",
            "Comment on earlier version.",
        );
    }
    store.mail(
        "new",
        "Mon, 23 Nov 2026 12:00:00 +0000",
        owner,
        "[PATCH v2 0/2] =?UTF-8?Q?caf=C3=A9_fix?=",
        "",
        "Fix allocator.\n\nchange-id: stable-id",
    );
    for number in 1..=2 {
        store.mail(
            &format!("part{number}"),
            "Mon, 23 Nov 2026 12:01:00 +0000",
            owner,
            &format!("[PATCH v2 {number}/2] part {number}"),
            "References: <new@example.com>\n",
            "Patch body.",
        );
    }
    store.mail(
        "collision",
        "Mon, 23 Nov 2026 13:00:00 +0000",
        "\"Contributor <contributor@example.com>\" <other@example.com>",
        "[PATCH] unrelated",
        "",
        "Not our submission.",
    );
    store.mail(
        "other",
        "Mon, 23 Nov 2026 14:00:00 +0000",
        "Author <author@example.com>",
        "[PATCH] another fix",
        "",
        "Another author's series.",
    );
    store.mail(
        "review",
        "Tue, 24 Nov 2026 12:00:00 +0000",
        "Contributor <alias@example.com>",
        "Re: [PATCH] another fix",
        "References: <other@example.com>\n",
        "Reviewed-by: Contributor <alias@example.com>",
    );
    store.mail("feedback", "Wed, 25 Nov 2026 12:00:00 +0000", "Reviewer <reviewer@example.com>",
        "Re: [PATCH v2 0/2] fix", "References: <new@example.com>\n\t<part1@example.com>\nMIME-Version: 1.0\nContent-Type: multipart/alternative; boundary=fixture\n",
        "--fixture\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\nPlease check the caf=C3=A9 locking.\n--fixture\nContent-Type: text/html\n\n<p>HTML fallback</p>\n--fixture--");
    store.mail(
        "old-applied",
        "Thu, 26 Nov 2026 12:00:00 +0000",
        "Maintainer <maintainer@example.com>",
        "Re: [PATCH 0/2] earlier fix",
        "References: <old@example.com>\n",
        "This series was applied to a maintainer tree.",
    );
    store.mail(
        "discussion",
        "Fri, 27 Nov 2026 12:00:00 +0000",
        "Author <author@example.com>",
        "Re: [PATCH] another fix",
        "References: <other@example.com> <review@example.com>\n",
        "Thanks for reviewing.",
    );
    store.mail(
        "boundary",
        "Mon, 30 Nov 2026 00:00:00 +0000",
        owner,
        "[PATCH] outside period",
        "",
        "Excluded from this report.",
    );
    store.run("notmuch", &["new"]);
    let before = store.snapshot();
    let git = store.0.join("git");
    let git = git.to_str().unwrap();
    store.run("git", &["-C", git, "init", "-q"]);
    store.run(
        "git",
        &[
            "-C",
            git,
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-qm",
            "sent v2",
        ],
    );
    store.run(
        "git",
        &[
            "-C",
            git,
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "tag",
            "-a",
            "sent/stable-id-v2",
            "-m",
            "cover\n\nchange-id: stable-id",
        ],
    );
    store.run(
        "git",
        &[
            "-C",
            git,
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--allow-empty",
            "-qm",
            "working v3",
        ],
    );
    fs::write(store.0.join("config.json"), r#"{"annotations":{"message:boundary@example.com":{"state":"closed"}}}"#)
        .unwrap();
    let output = store.cli().args(["--repo", git]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(before, store.snapshot());
    let report: Value =
        serde_json::from_str(&fs::read_to_string(store.0.join("output/activity.json")).unwrap()).unwrap();
    let events: Vec<_> =
        report["events"].as_array().unwrap().iter().map(|event| event["id"].as_str().unwrap()).collect();
    assert_eq!(
        events,
        [
            "start@example.com",
            "new@example.com",
            "review@example.com",
            "feedback@example.com",
            "old-applied@example.com",
            "discussion@example.com"
        ]
    );
    assert_eq!(report["series"].as_array().unwrap().len(), 1);
    let series = &report["series"][0];
    assert_eq!(series["latest_version"], 2);
    assert_eq!(series["state"], "feedback-received");
    assert_eq!(series["title"], "café fix");
    assert_eq!(series["b4_sent_tags"][0]["tag"], "refs/tags/sent/stable-id-v2");
    assert_eq!(report["events"][3]["summary"], "Please check the café locking.");
    assert_eq!(report["events"][2]["action"], "Reviewed");
    assert_eq!(report["events"][5]["action"], "Discussion update");
    let draft = fs::read_to_string(store.0.join("output/report.md")).unwrap();
    assert!(draft.contains("Revised v2: [café fix]"));
    assert!(!draft.contains("outside period"));
    let views = fs::read_to_string(store.0.join("views.rc")).unwrap();
    let mut labels = Vec::new();
    for line in views.lines().filter(|line| line.trim_start().starts_with('"')) {
        let values: Vec<String> = serde_json::Deserializer::from_str(line.trim().trim_end_matches('\\').trim())
            .into_iter()
            .map(|value| value.unwrap())
            .collect();
        let query = values[1].strip_prefix("notmuch://?query=").unwrap();
        labels.push(values[0].clone());
        let output = store.run("notmuch", &["count", query]);
        if values[0] == "Upstream feedback" {
            assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "4");
        }
    }
    assert_eq!(labels, ["Upstream activity", "Upstream unread", "Upstream waiting", "Upstream feedback"]);
}

#[test]
fn source_failure_does_not_write_partial_outputs() {
    let store = Store::new();
    fs::write(store.0.join("views.rc"), "previous views").unwrap();
    let output = store.cli().args(["--identity", "contributor@example.com"]).output().unwrap();
    assert!(!output.status.success());
    assert!(!store.0.join("output").exists());
    assert_eq!(fs::read_to_string(store.0.join("views.rc")).unwrap(), "previous views");
}

#[test]
fn excessive_period_returns_an_error_without_panicking() {
    let store = Store::new();
    let output = store
        .command(env!("CARGO_BIN_EXE_upstream-report"))
        .args(["--days", "9223372036854775807", "--identity", "contributor@example.com"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid period length"));
}
