//! Jira as the issue tracker, through `curl` with the credentials of
//! `.ferrule/jira.local.json`, read once on first use. Only reading an
//! issue is implemented. Filing, editing, commenting and searching answer
//! [`Error::Unsupported`].

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use super::tracker::{Found, IssueTracker, SearchState};
use super::{Comment, Error, Item, ItemRef, MAX_PAGES, creds, curl, json};
use crate::issue::filing::{IssueFiling, TextFiling};

/// An Atlassian document as plain text, one line per paragraph, heading,
/// list item and code line, so the line-based readers (`issue request`)
/// find their lines: a hard break starts a new line, a list item is
/// `- `, a mention or emoji is its text. A heading keeps its `#` marks, and
/// a link preview is its issue key or its URL. `site` is the Jira base URL.
fn adf_text(v: &Value, site: &str) -> String {
    const BLOCKS: &[&str] = &[
        "paragraph",
        "heading",
        "listItem",
        "codeBlock",
        "blockquote",
        "rule",
        "panel",
        "tableRow",
        "mediaSingle",
    ];
    fn walk(v: &Value, site: &str, out: &mut String) {
        match v {
            Value::Object(m) => {
                let kind = m.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "text" => out.push_str(m.get("text").and_then(Value::as_str).unwrap_or("")),
                    "hardBreak" => out.push('\n'),
                    "mention" | "emoji" => {
                        out.push_str(m["attrs"]["text"].as_str().unwrap_or(""));
                    }
                    "inlineCard" | "blockCard" | "embedCard" => {
                        out.push_str(&card_text(&v["attrs"], site));
                        if kind != "inlineCard" && !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                    }
                    _ => {
                        if kind == "listItem" {
                            out.push_str("- ");
                        }
                        if let Some(c) = m.get("content") {
                            if kind == "heading"
                                && let Some(level @ 1..=6) = v["attrs"]["level"].as_u64()
                                && c.as_array().is_some_and(|content| !content.is_empty())
                            {
                                out.extend((0..level).map(|_| '#'));
                                out.push(' ');
                            }
                            walk(c, site, out);
                        }
                        if BLOCKS.contains(&kind) && !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, site, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    walk(v, site, &mut out);
    out.trim_end().to_owned()
}

/// A link preview's text: the key for an issue on `site`, else the URL.
fn card_text(attrs: &Value, site: &str) -> String {
    let Some(url) = attrs["url"]
        .as_str()
        .or_else(|| attrs["data"]["url"].as_str())
    else {
        return String::new();
    };
    let browse = format!("{}/browse/", site.trim_end_matches('/'));
    match ItemRef::parse(url) {
        Ok(ItemRef::Key(key)) if url.starts_with(&browse) => key,
        _ => url.to_owned(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JiraCreds {
    base_url: String,
    email: String,
    api_token: String,
}

/// Whether a Jira status is not closed: its category is not `done`, whatever
/// the project names its statuses.
fn jira_open(status: &Value) -> bool {
    status["statusCategory"]["key"] != "done"
}

/// Every comment of a Jira issue: `get(start)` fetches the page from
/// `startAt=start`. Pages follow until `total` is reached.
fn jira_comments(mut get: impl FnMut(usize) -> Result<Value, Error>) -> Result<Vec<Value>, Error> {
    let mut out: Vec<Value> = Vec::new();
    for _ in 0..MAX_PAGES {
        let page = get(out.len())?;
        let got = page["comments"].as_array().map_or(0, Vec::len);
        out.extend(page["comments"].as_array().into_iter().flatten().cloned());
        let total = page["total"].as_u64().unwrap_or(0);
        if got == 0 || out.len() as u64 >= total {
            return Ok(out);
        }
    }
    Err(Error::Shape(format!(
        "jira: more than {MAX_PAGES} pages of comments"
    )))
}

/// The Jira issue tracker.
pub struct Jira {
    root: PathBuf,
    /// The credentials, or why they could not be read.
    creds: OnceCell<Result<JiraCreds, String>>,
}

impl Jira {
    /// The tracker for the project at `root`. Credentials are read on first use.
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Jira {
            root: root.to_owned(),
            creds: OnceCell::new(),
        }
    }

    fn creds(&self) -> Result<&JiraCreds, Error> {
        self.creds
            .get_or_init(|| {
                creds(&self.root, "jira.local.json").map_err(|e| match e {
                    Error::Credentials(m) => m,
                    other => other.to_string(),
                })
            })
            .as_ref()
            .map_err(|m| Error::Credentials(m.clone()))
    }

    fn get(&self, path: &str) -> Result<Value, Error> {
        let c = self.creds()?;
        let url = format!("{}/rest/api/3/{path}", c.base_url);
        json(&curl(&c.email, &c.api_token, &[&url], &self.root)?, "jira")
    }

    fn unsupported(&self, op: &'static str) -> Error {
        Error::unsupported(IssueTracker::name(self), op)
    }
}

impl IssueTracker for Jira {
    fn name(&self) -> &'static str {
        "Jira"
    }

    fn view(&self, issue: &ItemRef) -> Result<Item, Error> {
        let key = issue.segment();
        let site = &self.creds()?.base_url;
        let i = self.get(&format!(
            "issue/{key}?fields=summary,status,reporter,description"
        ))?;
        let comments = jira_comments(|start| {
            self.get(&format!(
                "issue/{key}/comment?orderBy=created&startAt={start}&maxResults=100"
            ))
        })?;
        let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
        let f = &i["fields"];
        Ok(Item {
            head: format!(
                "{} {} [{}]",
                s(&i["key"]),
                s(&f["summary"]),
                s(&f["status"]["name"])
            ),
            url: None,
            open: jira_open(&f["status"]),
            by: f["reporter"]["displayName"]
                .as_str()
                .unwrap_or("unknown")
                .to_owned(),
            body: adf_text(&f["description"], site),
            comments: comments
                .iter()
                .map(|c| Comment {
                    author: s(&c["author"]["displayName"]),
                    at: s(&c["created"]),
                    body: adf_text(&c["body"], site),
                })
                .collect(),
        })
    }

    fn create(&self, _title: &str, _body: &str) -> Result<ItemRef, Error> {
        Err(self.unsupported("issue create"))
    }

    fn edit(&self, _issue: &ItemRef, _title: &str, _body: &str) -> Result<(), Error> {
        Err(self.unsupported("issue edit"))
    }

    fn comment(&self, _issue: &ItemRef, _body: &str) -> Result<(), Error> {
        Err(self.unsupported("issue comment"))
    }

    fn find_open(&self, _title: &str) -> Result<Option<ItemRef>, Error> {
        Err(self.unsupported("issue search"))
    }

    fn search(&self, _: &[String], _: SearchState, _: usize) -> Result<Vec<Found>, Error> {
        Err(self.unsupported("issue search"))
    }

    fn filing(&self) -> Box<dyn IssueFiling + '_> {
        Box::new(TextFiling::new(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ut_jira_comments_follow_start_at_until_total() {
        let mut starts = Vec::new();
        let got = jira_comments(|start| {
            starts.push(start);
            let all = ["a", "b", "c"];
            let page: Vec<Value> = all
                .iter()
                .skip(start)
                .take(2)
                .map(|b| serde_json::json!({ "body": b }))
                .collect();
            Ok(serde_json::json!({ "comments": page, "total": 3 }))
        })
        .unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(starts, [0, 2]);
    }

    #[test]
    fn ut_jira_closed_by_status_category() {
        let st = |c: &str| serde_json::json!({ "name": "Shipped", "statusCategory": { "key": c } });
        assert!(!jira_open(&st("done")));
        assert!(jira_open(&st("indeterminate")));
        assert!(jira_open(&st("new")));
    }

    #[test]
    fn ut_adf_text_keeps_lines() {
        let v: Value = serde_json::from_str(
            r#"{"type":"doc","content":[
                {"type":"heading","content":[{"type":"text","text":"Goal"}]},
                {"type":"paragraph","content":[{"type":"text","text":"a "},{"type":"text","text":"b","marks":[{"type":"strong"}]},{"type":"hardBreak"},{"type":"text","text":"c"}]},
                {"type":"bulletList","content":[
                    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"one"}]}]},
                    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"mention","attrs":{"text":"@al"}}]}]}
                ]}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            adf_text(&v, "http://jira.test"),
            "Goal\na b\nc\n- one\n- @al"
        );
    }

    fn doc(blocks: &Value) -> Value {
        serde_json::json!({ "type": "doc", "content": blocks })
    }

    /// RU-R-082 — a heading keeps its level; one without a level or without
    /// content writes no marks.
    #[test]
    fn ut_adf_text_keeps_heading_levels() {
        let heading = |level: u8, text: &str| {
            serde_json::json!({
                "type": "heading",
                "attrs": {"level": level},
                "content": [{"type": "text", "text": text}],
            })
        };
        let v = doc(&serde_json::json!([
            heading(1, "One"),
            heading(2, "Two"),
            heading(6, "Six"),
            {"type": "heading", "attrs": {"level": 2}},
            {"type": "heading", "attrs": {"level": 2}, "content": []},
            {"type": "heading", "content": [{"type": "text", "text": "Bare"}]},
        ]));
        assert_eq!(
            adf_text(&v, "http://jira.test"),
            "# One\n## Two\n###### Six\nBare"
        );
    }

    fn card(kind: &str, url: &str) -> Value {
        serde_json::json!({"type": kind, "attrs": {"url": url}})
    }

    /// RU-R-083 — a preview of an issue on the same site reads as its key.
    #[test]
    fn ut_adf_text_reads_a_preview_as_a_key() {
        let inline = doc(&serde_json::json!([{"type": "paragraph", "content": [
            {"type": "text", "text": "see "},
            card("inlineCard", "http://jira.test/browse/KEY-1?focusedCommentId=1"),
            {"type": "text", "text": " now"},
        ]}]));
        assert_eq!(adf_text(&inline, "http://jira.test/"), "see KEY-1 now");
        let blocks = doc(&serde_json::json!([
            card("blockCard", "http://jira.test/browse/KEY-2"),
            {"type": "embedCard", "attrs": {"data": {"url": "http://jira.test/browse/KEY-3"}}},
            {"type": "paragraph", "content": [{"type": "text", "text": "end"}]},
        ]));
        assert_eq!(adf_text(&blocks, "http://jira.test"), "KEY-2\nKEY-3\nend");
    }

    /// RU-R-084 — any other preview reads as its URL.
    #[test]
    fn ut_adf_text_reads_another_preview_as_its_url() {
        for url in [
            "http://other.test/browse/KEY-1",
            "http://jira.test.evil/browse/KEY-1",
        ] {
            let v = doc(&serde_json::json!([card("blockCard", url)]));
            assert_eq!(adf_text(&v, "http://jira.test"), url);
        }
        let none = doc(&serde_json::json!([{"type": "inlineCard", "attrs": {}}]));
        assert_eq!(adf_text(&none, "http://jira.test"), "");
    }

    #[test]
    fn ut_jira_writes_unsupported_without_reading_credentials() {
        let jira = Jira::new(Path::new("/nonexistent"));
        let e = jira.create("t", "b").unwrap_err();
        assert!(matches!(
            e,
            Error::Unsupported {
                host: "Jira",
                op: "issue create"
            }
        ));
        assert_eq!(
            e.to_string(),
            "issue create is not implemented for Jira yet"
        );
        assert!(matches!(
            jira.view(&ItemRef::Key("KEY-1".into())),
            Err(Error::Credentials(_))
        ));
    }
}
