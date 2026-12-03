//! ferrule's entries in `.claude/settings.json`: its hooks and its
//! `permissions.deny` and `permissions.allow` rules, merged into whatever else the file holds.
//! Ferrule's hook entries are found by their command string; its deny and allow rules
//! by the lists the lock recorded.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::Error;

pub const PATH: &str = ".claude/settings.json";

/// The permission rules ferrule manages: the ones to deny and the ones to
/// allow.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Rules {
    pub deny: Vec<String>,
    pub allow: Vec<String>,
}

const SHIM: &str = "\"$CLAUDE_PROJECT_DIR\"/.ferrule/ferrule hook";

/// (event, entry) for every hook ferrule registers.
fn hooks() -> Vec<(&'static str, Value)> {
    let cmd = |what: &str| json!({"type": "command", "command": format!("{SHIM} {what}")});
    vec![
        (
            "PreToolUse",
            json!({"matcher": "Bash", "hooks": [cmd("shell"), cmd("attribution")]}),
        ),
        ("SessionStart", json!({"hooks": [cmd("session-start")]})),
    ]
}

/// Whether every hook of the entry is ferrule's.
fn ours(entry: &Value) -> bool {
    entry["hooks"]
        .as_array()
        .is_some_and(|hs| !hs.is_empty() && hs.iter().all(our_hook))
}

fn load(root: &Path) -> Result<Map<String, Value>, Error> {
    match std::fs::read_to_string(root.join(PATH)) {
        Ok(t) => match serde_json::from_str(&t) {
            Ok(Value::Object(m)) => Ok(m),
            Ok(_) => Err(Error::Settings("not a JSON object".to_owned())),
            Err(e) => Err(Error::Settings(e.to_string())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.into()),
    }
}

fn save(root: &Path, m: &Map<String, Value>) -> Result<(), Error> {
    let full = root.join(PATH);
    if let Some(dir) = full.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(m).map_err(|e| Error::Settings(e.to_string()))?;
    text.push('\n');
    std::fs::write(full, text)?;
    Ok(())
}

/// `m[key]` as an object, created when absent; refused when it is something
/// else, so that nothing of the user's is overwritten.
fn object<'a>(
    m: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Map<String, Value>, Error> {
    match m.entry(key).or_insert_with(|| Value::Object(Map::new())) {
        Value::Object(o) => Ok(o),
        _ => Err(Error::Settings(format!("{key} is not an object"))),
    }
}

/// `m[key]` as an array, created when absent; refused when it is something
/// else.
fn array<'a>(m: &'a mut Map<String, Value>, key: &str) -> Result<&'a mut Vec<Value>, Error> {
    match m.entry(key).or_insert_with(|| Value::Array(Vec::new())) {
        Value::Array(a) => Ok(a),
        _ => Err(Error::Settings(format!("{key} is not an array"))),
    }
}

/// Whether one hook is ferrule's.
fn our_hook(h: &Value) -> bool {
    h["command"]
        .as_str()
        .is_some_and(|c| c.contains(".ferrule/ferrule hook"))
}

/// Drops ferrule's hooks, also from an entry shared with the user's own
/// (the entry stays for theirs), and the `old` deny and allow rules; empty
/// containers ferrule leaves behind go too.
fn strip(m: &mut Map<String, Value>, old: &Rules) {
    if let Some(Value::Object(h)) = m.get_mut("hooks") {
        for (_, entries) in h.iter_mut() {
            if let Value::Array(a) = entries {
                for e in a.iter_mut() {
                    if let Some(Value::Array(hs)) = e.get_mut("hooks")
                        && hs.iter().any(our_hook)
                        && !hs.iter().all(our_hook)
                    {
                        hs.retain(|h| !our_hook(h));
                    }
                }
                a.retain(|e| !ours(e));
            }
        }
        h.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()));
    }
    if m.get("hooks")
        .and_then(Value::as_object)
        .is_some_and(Map::is_empty)
    {
        m.remove("hooks");
    }
    if let Some(Value::Object(p)) = m.get_mut("permissions") {
        for (key, olds) in [("deny", &old.deny), ("allow", &old.allow)] {
            if let Some(Value::Array(d)) = p.get_mut(key) {
                d.retain(|r| r.as_str().is_none_or(|r| !olds.iter().any(|o| o == r)));
                if d.is_empty() {
                    p.remove(key);
                }
            }
        }
        if p.is_empty() {
            m.remove("permissions");
        }
    }
}

/// Refuses a settings file install could not merge into, before anything
/// else is written: not JSON, or `hooks` or `permissions.deny` or
/// `permissions.allow` of the wrong shape.
pub fn validate(root: &Path) -> Result<(), Error> {
    let mut m = load(root)?;
    let hooks = object(&mut m, "hooks")?;
    for (event, _) in self::hooks() {
        array(hooks, event)?;
    }
    array(object(&mut m, "permissions")?, "deny")?;
    array(object(&mut m, "permissions")?, "allow")?;
    Ok(())
}

/// Pushes each of `wanted` the list lacks; the ones pushed, the user's own
/// being left alone.
fn push_missing(rules: &mut Vec<Value>, wanted: &[String]) -> Vec<String> {
    let mut added = Vec::new();
    for r in wanted {
        if !rules.iter().any(|v| v.as_str() == Some(r)) {
            rules.push(Value::String(r.clone()));
            added.push(r.clone());
        }
    }
    added
}

/// Merges ferrule's entries in; `locked` holds the rules ferrule added
/// before and becomes the ones it adds now: a rule the file already holds
/// (the user's own) is left alone and not recorded. Whether the file changed.
pub fn apply(root: &Path, wanted: &Rules, locked: &mut Rules) -> Result<bool, Error> {
    let before = load(root)?;
    let mut m = before.clone();
    strip(&mut m, locked);
    for (event, entry) in hooks() {
        array(object(&mut m, "hooks")?, event)?.push(entry);
    }
    let permissions = object(&mut m, "permissions")?;
    let deny = push_missing(array(permissions, "deny")?, &wanted.deny);
    let allow = push_missing(array(permissions, "allow")?, &wanted.allow);
    *locked = Rules { deny, allow };
    let changed = m != before;
    if changed {
        save(root, &m)?;
    }
    Ok(changed)
}

/// The strings of `permissions.<key>`.
fn held<'a>(m: &'a Map<String, Value>, key: &str) -> Vec<&'a str> {
    m.get("permissions")
        .and_then(|p| p.get(key))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Whether every `wanted` rule is held and no `locked` rule that `wanted`
/// has dropped is.
fn rules_in_step(have: &[&str], wanted: &[String], locked: &[String]) -> bool {
    wanted.iter().all(|d| have.contains(&d.as_str()))
        && !locked
            .iter()
            .any(|l| !wanted.contains(l) && have.contains(&l.as_str()))
}

/// Every ferrule hook present once, every wanted rule present, and none of
/// the `locked` rules ferrule added before that `wanted` has dropped.
pub fn in_step(root: &Path, wanted: &Rules, locked: &Rules) -> Result<bool, Error> {
    let m = load(root)?;
    let hooks_ok = hooks().iter().all(|(event, entry)| {
        m.get("hooks")
            .and_then(|h| h.get(*event))
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().filter(|e| ours(e)).eq(std::iter::once(entry)))
    });
    Ok(hooks_ok
        && rules_in_step(&held(&m, "deny"), &wanted.deny, &locked.deny)
        && rules_in_step(&held(&m, "allow"), &wanted.allow, &locked.allow))
}

/// Takes ferrule's entries out; whether the file changed.
pub fn remove(root: &Path, locked: &Rules) -> Result<bool, Error> {
    if !root.join(PATH).exists() {
        return Ok(false);
    }
    let before = load(root)?;
    let mut m = before.clone();
    strip(&mut m, locked);
    let changed = m != before;
    if changed {
        save(root, &m)?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ut_a_shared_entry_does_not_register_ferrule_twice() {
        let dir = tempfile::tempdir().unwrap();
        let shared = json!({"hooks": {"SessionStart": [{"hooks": [
            {"type": "command", "command": "echo mine"},
            {"type": "command", "command": format!("{SHIM} session-start")}
        ]}]}});
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        std::fs::write(dir.path().join(PATH), shared.to_string()).unwrap();
        apply(dir.path(), &Rules::default(), &mut Rules::default()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(PATH)).unwrap();
        assert_eq!(text.matches("session-start").count(), 1, "{text}");
        assert!(text.contains("echo mine"), "{text}");
    }

    #[test]
    fn ut_validate_refuses_a_wrong_shape() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        std::fs::write(dir.path().join(PATH), r#"{"hooks": []}"#).unwrap();
        assert!(validate(dir.path()).is_err());
        std::fs::write(dir.path().join(PATH), r#"{"permissions": {"allow": "x"}}"#).unwrap();
        assert!(validate(dir.path()).is_err());
    }
}
