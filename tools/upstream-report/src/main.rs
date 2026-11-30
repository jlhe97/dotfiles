use chrono::{Duration, NaiveDate, TimeZone, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn command(args: &[&str]) -> Result<String> {
    let output = Command::new(args[0]).args(&args[1..]).output()?;
    if !output.status.success() {
        return Err(format!("{}: {}", args[0], String::from_utf8_lossy(&output.stderr).trim()).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    array(value, key).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn capture(pattern: &str, value: &str) -> Option<String> {
    Regex::new(pattern).unwrap().captures(value)?.get(1).map(|value| value.as_str().to_owned())
}

fn matches(pattern: &str, value: &str) -> bool {
    Regex::new(pattern).unwrap().is_match(value)
}

fn unquoted(body: &str) -> String {
    body.lines().filter(|line| !line.trim_start().starts_with('>')).collect::<Vec<_>>().join("\n")
}

fn synopsis(body: &str) -> String {
    let body = unquoted(body);
    let mut lines = Vec::new();
    for line in body.lines() {
        if ["diff --git ", "---", "-- "].iter().any(|prefix| line.starts_with(prefix)) {
            break;
        }
        if matches(r"^(On .*wrote:|[A-Za-z-]+-by:|(?:To|Cc|Fixes|Link):)", line)
            || matches(r"(?i)^(?:Hi(?:\s+[^.!]+)?|Hello)[,:!]?$", line.trim())
        {
            continue;
        }
        if line.trim().is_empty() {
            if !lines.is_empty() {
                break;
            }
        } else {
            lines.push(line.trim());
        }
    }
    let result = lines.join(" ");
    if result.chars().count() > 280 {
        result.chars().take(277).collect::<String>() + "..."
    } else {
        result
    }
}

fn query_quote(value: &str) -> String {
    // Xapian doubles embedded quotes.
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn thread_query(query: &str) -> String {
    format!("thread:{}", query_quote(&format!("{{{query}}}")))
}

fn id_query(ids: &[String]) -> String {
    if ids.is_empty() {
        return "id:upstream-report-empty-view".into();
    }
    format!("({})", ids.iter().map(|id| format!("id:{}", query_quote(id))).collect::<Vec<_>>().join(" or "))
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~@".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut result = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&String::from_utf8_lossy(&bytes[index + 1..index + 3]), 16) {
                result.push(byte);
                index += 3;
                continue;
            }
        }
        result.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

fn link(id: &str) -> String {
    format!("https://lore.kernel.org/r/{}", encode(id))
}
fn date(timestamp: i64) -> String {
    Utc.timestamp_opt(timestamp, 0).unwrap().to_rfc3339()
}
fn day(timestamp: i64) -> String {
    date(timestamp)[..10].to_owned()
}

fn references(raw: &str) -> Vec<String> {
    let pattern = Regex::new(r"<([^<>]+)>").unwrap();
    let mut headers = Vec::<String>::new();
    for line in raw.lines() {
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(header) = headers.last_mut() {
                header.push_str(line);
            }
        } else {
            headers.push(line.to_owned());
        }
    }
    let mut result = Vec::new();
    for name in ["references:", "in-reply-to:"] {
        for header in &headers {
            if header.to_lowercase().starts_with(name) {
                result.extend(pattern.captures_iter(header).map(|cap| cap[1].to_owned()));
            }
        }
    }
    result
}

fn plain_body(parts: &Value) -> Option<String> {
    for part in parts.as_array()? {
        if text(part, "content-type") == "text/plain" {
            if let Some(body) = part["content"].as_str() {
                return Some(body.to_owned());
            }
        }
        if let Some(body) = plain_body(&part["content"]) {
            return Some(body);
        }
    }
    None
}

fn author_matches(sender: &str, identities: &[String]) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    let mut start = None;
    let mut addresses = Vec::new();
    for (index, character) in sender.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if quoted && character == '\\' {
            escaped = true;
            continue;
        }
        if start.is_none() && character == '"' {
            quoted = !quoted;
        }
        if quoted {
            continue;
        }
        match character {
            '<' => start = Some(index + 1),
            '>' => {
                if let Some(start) = start.take() {
                    addresses.push(sender[start..index].trim().to_lowercase());
                }
            }
            _ => {}
        }
    }
    if addresses.is_empty() && !quoted {
        addresses.extend(sender.split(',').map(|address| address.trim().to_lowercase()));
    }
    addresses.iter().any(|address| identities.contains(address))
}

#[derive(Clone)]
struct Message {
    id: String,
    thread: String,
    timestamp: i64,
    sender: String,
    own: bool,
    body: String,
    references: Vec<String>,
    patch: bool,
    title: String,
    version: u32,
    position: u32,
    total: u32,
    resend: bool,
    change_id: Option<String>,
    previous: Vec<String>,
    summary: String,
}

impl Message {
    fn parse(item: &Value, identities: &[String], thread: &str, raw: &str) -> Result<Self> {
        let sender = text(&item["headers"], "From").to_owned();
        let subject = text(&item["headers"], "Subject");
        let body = plain_body(&item["body"]).unwrap_or_default();
        let unquoted = unquoted(&body);
        let pattern = Regex::new(r"(?i)^\[PATCH\b([^]]*)\]\s*(.*)").unwrap();
        let patch = pattern.captures(subject);
        let prefix = patch.as_ref().map(|cap| cap[1].to_owned()).unwrap_or_default();
        let position = Regex::new(r"\b(\d+)/(\d+)\b").unwrap();
        let position = position.captures(&prefix);
        let part = position.as_ref().map(|cap| cap[1].parse()).transpose()?.unwrap_or(1);
        let total = position.as_ref().map(|cap| cap[2].parse()).transpose()?.unwrap_or(1);
        if total == 0 || part > total {
            return Err("invalid patch counter".into());
        }
        let own = author_matches(&sender, identities);
        Ok(Self {
            id: text(item, "id").to_owned(),
            thread: thread.to_owned(),
            timestamp: item["timestamp"].as_i64().ok_or("missing message timestamp")?,
            own,
            sender,
            references: references(raw),
            patch: patch.is_some(),
            title: patch.map(|cap| cap[2].to_owned()).unwrap_or_else(|| subject.to_owned()),
            version: capture(r"(?i)\bv(\d+)\b", &prefix).and_then(|value| value.parse().ok()).unwrap_or(1),
            position: part,
            total,
            resend: matches(r"(?i)\bRESEND\b", &prefix),
            change_id: capture(r"(?im)^change-id:\s*(\S+)", &unquoted),
            previous: Regex::new(r"(?im)^(?:v\d+|Link to v\d+):\s*https://lore\.kernel\.org/[^/]+/([^/\s]+)")
                .unwrap()
                .captures_iter(&unquoted)
                .map(|cap| decode(&cap[1]))
                .collect(),
            summary: synopsis(&body),
            body,
        })
    }
    fn notice(&self) -> bool {
        matches(r"(?im)^(?:Applied,\s*thanks\b|This (?:series|patch) was applied to\b)", &unquoted(&self.body))
    }
}

fn walk(value: &Value, output: &mut Vec<Value>) {
    if value.get("id").is_some() && value.get("filename").is_some() {
        output.push(value.clone());
    } else if let Some(items) = value.as_array() {
        for item in items {
            walk(item, output);
        }
    }
}

fn load_mail(identities: &[String], watched: &[String], until: i64) -> Result<Vec<Message>> {
    let mut seeds: Vec<String> = identities.iter().map(|id| format!("from:{}", query_quote(id))).collect();
    seeds.extend(watched.iter().map(|id| format!("id:{}", query_quote(id))));
    let query = format!("({})", seeds.join(" or "));
    let threads: Vec<String> = serde_json::from_str(&command(&[
        "notmuch",
        "search",
        "--format=json",
        "--output=threads",
        "--exclude=false",
        &query,
    ])?)?;
    let mut messages = BTreeMap::new();
    for thread in threads {
        let tree: Value = serde_json::from_str(&command(&[
            "notmuch",
            "show",
            "--format=json",
            "--body=true",
            "--entire-thread=true",
            "--exclude=false",
            &format!("thread:{thread}"),
        ])?)?;
        let mut items = Vec::new();
        walk(&tree, &mut items);
        for item in items {
            if item["timestamp"].as_i64().ok_or("missing message timestamp")? >= until {
                continue;
            }
            let path = strings(&item, "filename")
                .into_iter()
                .find(|path| Path::new(path).is_file())
                .ok_or_else(|| format!("indexed message missing on disk: {}", text(&item, "id")))?;
            let raw = String::from_utf8_lossy(&fs::read(path)?).into_owned();
            let message = Message::parse(&item, identities, &thread, &raw)?;
            messages.insert(message.id.clone(), message);
        }
    }
    let mut messages: Vec<_> = messages.into_values().collect();
    messages.sort_by(|a, b| (a.timestamp, &a.id).cmp(&(b.timestamp, &b.id)));
    Ok(messages)
}

fn expand(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(path)
    }
}
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"))
}

fn b4_history(repositories: &[String]) -> (Vec<Value>, Vec<String>) {
    let mut records = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();
    for repository in repositories {
        let read = || -> Result<Vec<Value>> {
            let path = fs::canonicalize(expand(repository))?;
            let path = path.to_str().ok_or("non-UTF8 repository path")?;
            let mut records = Vec::new();
            for tag in command(&["git", "-C", path, "for-each-ref", "--format=%(refname)", "refs/tags/sent/"])?.lines()
            {
                let body = command(&["git", "-C", path, "cat-file", "-p", tag])?;
                if let Some(change) = capture(r"(?im)^change-id:\s*(\S+)", &body) {
                    records.push(json!({"change_id":change,"tag":tag,"repository":path}));
                }
            }
            Ok(records)
        };
        match read() {
            Ok(items) => {
                for item in items {
                    if seen.insert(text(&item, "tag").to_owned()) {
                        records.push(item);
                    }
                }
            }
            Err(error) => warnings.push(error.to_string()),
        }
    }
    (records, warnings)
}

fn root(parents: &HashMap<String, String>, thread: &str) -> String {
    let mut result = thread.to_owned();
    while parents[&result] != result {
        result = parents[&result].clone();
    }
    result
}

struct Revision<'a> {
    thread: &'a str,
    message: &'a Message,
    patches: Vec<&'a Message>,
    timestamp: i64,
}

type RevisionKey<'a> = (&'a str, u32, &'a str);

fn build_report(
    all: &[Message],
    identities: &[String],
    since: i64,
    until: i64,
    annotations: &Value,
    history: &[Value],
    watched: &[String],
) -> Value {
    let messages: Vec<_> = all.iter().filter(|message| message.timestamp < until).collect();
    let patches: Vec<_> = messages.iter().copied().filter(|message| message.own && message.patch).collect();
    let mut parents: HashMap<_, _> =
        patches.iter().map(|message| (message.thread.clone(), message.thread.clone())).collect();
    let by_id: HashMap<_, _> = messages.iter().map(|message| (message.id.as_str(), *message)).collect();
    let mut changes: HashMap<&str, &str> = HashMap::new();
    for message in &patches {
        if let Some(change) = &message.change_id {
            let previous = changes.entry(change).or_insert(&message.thread);
            let (left, right) = (root(&parents, &message.thread), root(&parents, previous));
            parents.insert(left, right);
        }
        for previous in &message.previous {
            if let Some(previous) =
                by_id.get(previous.as_str()).filter(|previous| parents.contains_key(&previous.thread))
            {
                let (left, right) = (root(&parents, &message.thread), root(&parents, &previous.thread));
                parents.insert(left, right);
            }
        }
    }
    let mut keys = HashMap::new();
    let mut anchors: HashMap<String, Vec<&Message>> = HashMap::new();
    for message in &patches {
        let group = root(&parents, &message.thread);
        anchors.entry(group.clone()).or_default().push(message);
        if let Some(change) = &message.change_id {
            keys.insert(group, change.clone());
        }
    }
    for (group, messages) in anchors {
        let anchor = messages.iter().min_by_key(|message| (message.timestamp, message.position, &message.id)).unwrap();
        keys.entry(group).or_insert_with(|| format!("message:{}", anchor.id));
    }
    let mut groups: BTreeMap<String, BTreeMap<RevisionKey<'_>, Vec<&Message>>> = BTreeMap::new();
    for &message in &patches {
        let related = |candidate: &&Message| {
            candidate.own
                && candidate.patch
                && candidate.thread == message.thread
                && candidate.version == message.version
                && candidate.total == message.total
                && (!message.resend || candidate.resend)
        };
        let referenced = |position| {
            message
                .references
                .iter()
                .rev()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .filter(related)
                .find(|candidate| candidate.position == position)
        };
        let recent = |position| {
            patches
                .iter()
                .copied()
                .filter(related)
                .filter(|candidate| candidate.position == position && candidate.timestamp <= message.timestamp)
                .max_by_key(|candidate| candidate.timestamp)
        };
        let anchor = if message.position == 0 {
            message.id.as_str()
        } else if let Some(cover) = referenced(0).or_else(|| recent(0)) {
            cover.id.as_str()
        } else if message.position == 1 {
            message.id.as_str()
        } else {
            referenced(1).or_else(|| recent(1)).map(|first| first.id.as_str()).unwrap_or("")
        };
        groups
            .entry(keys[&root(&parents, &message.thread)].clone())
            .or_default()
            .entry((&message.thread, message.version, anchor))
            .or_default()
            .push(message);
    }
    let mut series = Vec::new();
    let mut events = Vec::new();
    let mut covered = HashSet::new();
    let application_parts = Regex::new(r"\[(\d+)/(\d+)\]").unwrap();
    for (key, threads) in groups {
        let mut revisions = Vec::new();
        for ((thread, _, _), patches) in threads {
            let message = *patches.iter().min_by_key(|message| (message.position, message.timestamp)).unwrap();
            let timestamp = patches.iter().map(|message| message.timestamp).min().unwrap();
            revisions.push(Revision { thread, message, patches, timestamp });
        }
        revisions.sort_by_key(|revision| revision.timestamp);
        let latest = revisions.last().unwrap();
        let representative = latest.message;
        let threads: HashSet<_> = revisions.iter().map(|revision| revision.thread).collect();
        let conversation: Vec<_> =
            messages.iter().copied().filter(|message| threads.contains(message.thread.as_str())).collect();
        covered.extend(conversation.iter().map(|message| message.id.as_str()));
        let latest_ids: HashSet<_> = latest.patches.iter().map(|message| message.id.as_str()).collect();
        let incoming: Vec<_> = conversation
            .iter()
            .copied()
            .filter(|message| {
                !message.own
                    && message.timestamp >= latest.timestamp
                    && message.thread == latest.thread
                    && (message.references.is_empty()
                        || message.references.iter().any(|id| latest_ids.contains(id.as_str())))
            })
            .collect();
        let own_replies: Vec<_> = conversation
            .iter()
            .copied()
            .filter(|message| message.own && !message.patch && message.thread == latest.thread)
            .collect();
        let notices: Vec<_> = incoming.iter().copied().filter(|message| message.notice()).collect();
        let annotation = annotations.get(&key).cloned().unwrap_or_else(|| json!({}));
        let complete = notices.iter().any(|message| {
            let body = unquoted(&message.body);
            matches(r"(?im)^This series was applied to\b", &body) || representative.total == 1 || {
                let positions: HashSet<_> = application_parts
                    .captures_iter(&body)
                    .filter(|cap| cap[2].parse::<u32>().ok() == Some(representative.total))
                    .filter_map(|cap| cap[1].parse::<u32>().ok())
                    .collect();
                (1..=representative.total).all(|position| positions.contains(&position))
            }
        });
        let state = if text(&annotation, "state") == "closed" {
            "closed"
        } else if complete {
            "application-reported"
        } else if !notices.is_empty() {
            "partial-application-reported"
        } else if !incoming.is_empty() {
            "feedback-received"
        } else {
            "awaiting-response"
        };
        let revision_values: Vec<_> = revisions.iter().map(|revision| json!({
            "thread":revision.thread,"patch_ids":revision.patches.iter().map(|message| &message.id).collect::<Vec<_>>(),
            "timestamp":revision.timestamp,"received_parts":revision.patches.iter().filter(|message| message.position>0).map(|message| message.position).collect::<HashSet<_>>().len(),
            "expected_parts":revision.message.total,"version":revision.message.version,"url":link(&revision.message.id)
        })).collect();
        series.push(json!({"key":key,"title":representative.title,"url":link(&representative.id),
            "latest_version":representative.version,"latest_date":date(representative.timestamp),"state":state,
            "age_days":(until-latest.timestamp)/86400,"annotation":annotation,
            "latest_reply":incoming.last().map(|message| link(&message.id)),
            "last_activity":conversation.iter().map(|message| message.timestamp).max().unwrap(),
            "my_reply_after_feedback":incoming.last().zip(own_replies.last()).map(|(incoming,own)|own.timestamp>incoming.timestamp).unwrap_or(false),
            "revisions":revision_values,"b4_sent_tags":history.iter().filter(|record|text(record,"change_id")==key).collect::<Vec<_>>(),
            "application_evidence":notices.iter().map(|message|link(&message.id)).collect::<Vec<_>>()
        }));
        for (index, revision) in revisions
            .iter()
            .enumerate()
            .filter(|(_, revision)| since <= revision.timestamp && revision.timestamp < until)
        {
            let action = if revision.message.resend {
                "Resubmitted"
            } else if index > 0 && revision.message.version > revisions[index - 1].message.version {
                "Revised"
            } else {
                "Submitted"
            };
            events.push(event(revision.message, action, Some(&key)));
        }
    }
    for message in &messages {
        if message.timestamp < since || (message.own && message.patch) {
            continue;
        }
        let action = if message.own {
            let review = capture(r"(?im)^Reviewed-by:\s*.*<([^<>]+)>", &unquoted(&message.body));
            if review.map(|address| identities.contains(&address.to_lowercase())).unwrap_or(false) {
                "Reviewed"
            } else {
                "Commented"
            }
        } else if covered.contains(message.id.as_str()) {
            if message.notice() {
                "Application reported"
            } else {
                "Received feedback"
            }
        } else {
            let participated = messages
                .iter()
                .any(|other| other.thread == message.thread && other.own && other.timestamp <= message.timestamp);
            let watching = messages.iter().any(|other| other.thread == message.thread && watched.contains(&other.id));
            if !participated && !watching {
                continue;
            }
            "Discussion update"
        };
        events.push(event(message, action, None));
    }
    events.sort_by(|a, b| (a["timestamp"].as_i64(), text(a, "id")).cmp(&(b["timestamp"].as_i64(), text(b, "id"))));
    series.sort_by_key(|item| std::cmp::Reverse(item["last_activity"].as_i64()));
    json!({"events":events,"series":series,"messages_read":messages.len(),"identities":identities,"since":since,"until":until})
}

fn event(message: &Message, action: &str, key: Option<&str>) -> Value {
    let title = Regex::new(r"(?i)^(?:Re:\s*)+").unwrap().replace(&message.title, "");
    let title = Regex::new(r"^\[[^]]+\]\s*").unwrap().replace(&title, "").into_owned();
    let summary = if action == "Application reported" {
        unquoted(&message.body)
            .lines()
            .find(|line| matches(r"(?i)^(?:Applied,\s*thanks\b|This (?:series|patch) was applied to\b)", line))
            .unwrap_or_default()
            .trim()
            .to_owned()
    } else {
        message.summary.clone()
    };
    json!({"id":message.id,"timestamp":message.timestamp,"date":date(message.timestamp),"action":action,
        "title":title,"version":if message.patch {Some(message.version)}else{None},"sender":message.sender,
        "url":link(&message.id),"summary":summary,"series_key":key})
}

fn md(value: &str) -> String {
    value.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]").replace('|', "\\|").replace('\n', " ")
}

fn state_label(state: &str) -> &str {
    match state {
        "awaiting-response" => "No response found",
        "feedback-received" => "Feedback received",
        "partial-application-reported" => "Application reported for part of the series",
        "closed" => "Closed",
        _ => state,
    }
}

fn render(report: &Value, warnings: &[String]) -> String {
    let mut lines = vec![
        format!(
            "# Upstream activity: {} – {}",
            day(report["since"].as_i64().unwrap()),
            day(report["until"].as_i64().unwrap() - 1)
        ),
        String::new(),
        "## UPSTREAM".into(),
        String::new(),
    ];
    for item in array(report, "events") {
        let version = item["version"].as_u64().map(|version| format!(" v{version}")).unwrap_or_default();
        lines.push(format!(
            "- {}{}: [{}]({}) ({}).",
            text(item, "action"),
            version,
            md(text(item, "title")),
            text(item, "url"),
            &text(item, "date")[..10]
        ));
        if !text(item, "summary").is_empty() {
            lines.push(format!("  - {}", md(text(item, "summary"))));
        }
    }
    if array(report, "events").is_empty() {
        lines.push("- No activity found in the indexed mail for this period.".into());
    }
    lines.extend([
        String::new(),
        "## Outstanding contributions".into(),
        String::new(),
        "| Series | Last submission | Mail evidence |".into(),
        "|---|---|---|".into(),
    ]);
    let pending: Vec<_> = array(report, "series")
        .iter()
        .filter(|item| !matches!(text(item, "state"), "application-reported" | "closed"))
        .collect();
    for item in &pending {
        let mut state = state_label(text(item, "state")).to_owned();
        if text(item, "state") == "feedback-received" && item["my_reply_after_feedback"] == true {
            state.push_str("; you replied afterward");
        }
        if !text(&item["annotation"], "note").is_empty() {
            state.push_str(&format!(": {}", text(&item["annotation"], "note")));
        }
        lines.push(format!(
            "| [{}]({}) | v{}, {} | {} |",
            md(text(item, "title")),
            text(item, "url"),
            item["latest_version"],
            &text(item, "latest_date")[..10],
            md(&state)
        ));
    }
    if pending.is_empty() {
        lines.push("| — | — | None found |".into());
    }
    lines.extend([
        String::new(),
        "## Source coverage".into(),
        String::new(),
        format!(
            "Local Notmuch: {} messages for {}.",
            report["messages_read"],
            strings(report, "identities").join(", ")
        ),
        "UTC; end exclusive. Application notices are mail evidence, not Git verification.".into(),
    ]);
    for item in array(report, "series") {
        for revision in array(item, "revisions") {
            if revision["received_parts"].as_u64() < revision["expected_parts"].as_u64() {
                lines.push(format!(
                    "- Incomplete indexed revision: [{}]({}): {}/{} patch parts.",
                    md(text(item, "title")),
                    text(revision, "url"),
                    revision["received_parts"],
                    revision["expected_parts"]
                ));
            }
        }
    }
    lines.extend(warnings.iter().map(|warning| format!("- {}", md(warning))));
    lines.join("\n") + "\n"
}

fn render_status(report: &Value) -> String {
    let mut lines = vec![
        "# Upstream contribution status".into(),
        String::new(),
        format!("As of {} (UTC; exclusive).", day(report["until"].as_i64().unwrap())),
        String::new(),
        "| Series | Latest revision | State | Evidence |".into(),
        "|---|---|---|---|".into(),
    ];
    for item in array(report, "series") {
        let mut evidence = strings(item, "application_evidence");
        if evidence.is_empty() && !text(item, "latest_reply").is_empty() {
            evidence.push(text(item, "latest_reply").into());
        }
        let links = if evidence.is_empty() {
            "No response found in index".into()
        } else {
            evidence
                .iter()
                .enumerate()
                .map(|(index, url)| format!("[message {}]({url})", index + 1))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut state = text(item, "state").replace('-', " ");
        if !text(&item["annotation"], "note").is_empty() {
            state.push_str(&format!(": {}", text(&item["annotation"], "note")));
        }
        lines.push(format!(
            "| [{}]({}) | v{}, {} | {} | {} |",
            md(text(item, "title")),
            text(item, "url"),
            item["latest_version"],
            &text(item, "latest_date")[..10],
            md(&state),
            links
        ));
    }
    lines.extend([String::new(), "Mail evidence; Git inclusion is not verified.".into()]);
    lines.join("\n") + "\n"
}

fn views(report: &Value, watched: &[String]) -> String {
    let mut seeds: Vec<_> =
        strings(report, "identities").iter().map(|identity| format!("from:{}", query_quote(identity))).collect();
    if !watched.is_empty() {
        seeds.push(id_query(watched));
    }
    let seed = format!("({})", seeds.join(" or "));
    let mut queries = vec![
        ("Upstream activity", thread_query(&seed)),
        ("Upstream unread", format!("{} and tag:unread and not {seed}", thread_query(&seed))),
    ];
    for (label, state) in [("Upstream waiting", "awaiting-response"), ("Upstream feedback", "feedback-received")] {
        let ids = array(report, "series")
            .iter()
            .filter(|item| text(item, "state") == state)
            .map(|item| array(item, "revisions").last().unwrap()["patch_ids"][0].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        queries.push((label, thread_query(&id_query(&ids))));
    }
    "# Generated; do not edit.\nvirtual-mailboxes \\\n".to_owned()
        + &queries
            .iter()
            .map(|(label, query)| format!("    {} {}", json!(label), json!(format!("notmuch://?query={query}"))))
            .collect::<Vec<_>>()
            .join(" \\\n")
        + "\n"
}

fn atomic_write(path: &Path, value: &str) -> Result<()> {
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".upstream-report-{}", std::process::id()));
    fs::write(&temporary, value)?;
    let result = fs::rename(&temporary, path);
    if temporary.exists() {
        fs::remove_file(temporary)?;
    }
    Ok(result?)
}

struct Args {
    since: Option<NaiveDate>,
    until: Option<NaiveDate>,
    days: i64,
    identities: Vec<String>,
    repositories: Vec<String>,
    config: PathBuf,
    output: Option<PathBuf>,
    views: Option<PathBuf>,
}

fn args() -> Result<Option<Args>> {
    let mut result = Args {
        since: None,
        until: None,
        days: 14,
        identities: Vec::new(),
        repositories: Vec::new(),
        config: home().join(".config/upstream-report/config.json"),
        output: None,
        views: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        if option == "--help" || option == "-h" {
            println!("upstream-report [--since YYYY-MM-DD] [--until YYYY-MM-DD] [--days N]\n  [--identity EMAIL] [--repo PATH] [--config PATH] [--output-dir PATH] [--views PATH]\nDates are UTC; until is exclusive. Default: previous 14 complete days.");
            return Ok(None);
        }
        let value = args.next().ok_or_else(|| format!("missing value for {option}"))?;
        match option.as_str() {
            "--since" => result.since = Some(value.parse()?),
            "--until" => result.until = Some(value.parse()?),
            "--days" => result.days = value.parse()?,
            "--identity" => result.identities.push(value),
            "--repo" => result.repositories.push(value),
            "--config" => result.config = expand(&value),
            "--output-dir" => result.output = Some(expand(&value)),
            "--views" => result.views = Some(expand(&value)),
            _ => return Err(format!("unknown option: {option}").into()),
        }
    }
    Ok(Some(result))
}

fn run() -> Result<()> {
    let Some(args) = args()? else { return Ok(()) };
    let config: Value =
        if args.config.exists() { serde_json::from_str(&fs::read_to_string(&args.config)?)? } else { json!({}) };
    let mut identities = if args.identities.is_empty() { strings(&config, "identities") } else { args.identities };
    if identities.is_empty() {
        identities.extend(command(&["notmuch", "config", "get", "user.primary_email"])?.lines().map(str::to_owned));
        identities.extend(command(&["notmuch", "config", "get", "user.other_email"])?.lines().map(str::to_owned));
    }
    identities = identities
        .into_iter()
        .filter(|identity| !identity.trim().is_empty())
        .map(|identity| identity.to_lowercase())
        .collect();
    identities.sort();
    identities.dedup();
    if identities.is_empty() {
        return Err("configure a Notmuch identity or pass --identity".into());
    }
    let until = args.until.unwrap_or_else(|| Utc::now().date_naive());
    let since = match args.since {
        Some(since) => since,
        None => until
            .checked_sub_signed(Duration::try_days(args.days).ok_or("invalid period length")?)
            .ok_or("period exceeds date range")?,
    };
    if since >= until {
        return Err("since must be earlier than until".into());
    }
    let (since, until) = (
        since.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
        until.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
    );
    let watched = strings(&config, "watched_message_ids");
    let now = Utc::now().timestamp() + 1;
    let messages = load_mail(&identities, &watched, if args.views.is_some() { now.max(until) } else { until })?;
    let mut repositories = args.repositories;
    repositories.extend(strings(&config, "repositories"));
    let (history, warnings) = b4_history(&repositories);
    let mut report = build_report(&messages, &identities, since, until, &config["annotations"], &history, &watched);
    report["warnings"] = json!(warnings);
    report["database"] = json!(command(&["notmuch", "config", "get", "database.path"])?.trim());
    report["generated_at"] = json!(Utc::now().to_rfc3339());
    let content = render(&report, &warnings);
    if let Some(output) = args.output {
        fs::create_dir_all(&output)?;
        fs::write(output.join("report.md"), content)?;
        fs::write(output.join("status.md"), render_status(&report))?;
        fs::write(output.join("activity.json"), serde_json::to_string_pretty(&report)? + "\n")?;
        println!("{}", output.join("report.md").display());
    } else {
        print!("{content}");
    }
    if let Some(path) = args.views {
        let current = build_report(&messages, &identities, since, now, &config["annotations"], &history, &watched);
        atomic_write(&path, &views(&current, &watched))?;
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("upstream-report: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests;
