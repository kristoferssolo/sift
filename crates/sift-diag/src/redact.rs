//! Removal of secrets, home paths and user names from text and settings

use std::{cmp::Reverse, env, path::Path};

use serde_json::{Map, Value};

/// Replacement for a secret value
pub const REDACTED: &str = "<redacted>";

/// Replacement for the user's home directory
const HOME: &str = "~";

/// Replacement for a user name outside the home path
const USER: &str = "<user>";

/// Lowercased fragments that mark a key as secret, such as `POESESSID`, `access_token`
/// or `Authorization`
const SECRET_KEYS: &[&str] = &[
    "token",
    "secret",
    "passw",
    "sessid",
    "sessionid",
    "session_id",
    "session-id",
    "cookie",
    "auth",
    "apikey",
    "api_key",
    "api-key",
    "credential",
    "private_key",
];

/// Schemes whose next word is the credential, as in `Authorization: Bearer <token>`
const AUTH_SCHEMES: &[&str] = &["bearer", "basic", "token"];

/// Runs of at least this many hex digits look like session ids (`POESESSID` has 32)
const MIN_HEX_SECRET: usize = 32;

/// Shortest path treated as a home directory; shorter values would erase every `/`
const MIN_HOME_LEN: usize = 3;

/// Shortest user name replaced in free text
const MIN_USER_LEN: usize = 2;

/// Redacts text and settings for the diagnostics bundle
///
/// Applied in order: home directory to `~`, `key=value` and `key: value` pairs whose
/// key looks secret, credentials after `Bearer`/`Basic`/`Token`, `-` or `_` separated
/// hex runs of 32 or more
/// digits, then whole-word user names. Matching ignores ASCII case. User names shorter
/// than two characters are left alone
#[derive(Clone, Debug, Default)]
pub struct Redactor {
    homes: Vec<String>,
    users: Vec<String>,
}

impl Redactor {
    /// A redactor for an explicit home directory and user names
    #[must_use]
    pub fn new<'a>(home: Option<&Path>, users: impl IntoIterator<Item = &'a str>) -> Self {
        let home = home
            .and_then(Path::to_str)
            .map(|home| home.trim_end_matches(['/', '\\']))
            .filter(|home| home.len() >= MIN_HOME_LEN);
        let mut homes: Vec<String> = home
            .into_iter()
            .flat_map(|home| {
                [
                    home.to_owned(),
                    home.replace('\\', "/"),
                    home.replace('/', "\\"),
                    home.replace('\\', "\\\\"),
                    home.replace('/', "\\\\"),
                ]
            })
            .collect();
        homes.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        homes.dedup();
        let home_user = home
            .and_then(|home| home.rsplit(['/', '\\']).next())
            .map(str::to_owned);
        let mut users: Vec<String> = users
            .into_iter()
            .map(str::to_owned)
            .chain(home_user)
            .filter(|user| user.chars().count() >= MIN_USER_LEN)
            .collect();
        users.sort_by_key(|user| (Reverse(user.len()), user.to_ascii_lowercase()));
        users.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        Self { homes, users }
    }

    /// A redactor for the current user's home directory and login names
    #[must_use]
    pub fn from_env() -> Self {
        let home = env::home_dir();
        let users: Vec<String> = ["USER", "USERNAME", "LOGNAME"]
            .into_iter()
            .filter_map(|key| env::var(key).ok())
            .collect();
        Self::new(home.as_deref(), users.iter().map(String::as_str))
    }

    /// Redacted copy of free text such as a log line or crash report
    #[must_use]
    pub fn text(&self, input: &str) -> String {
        let mut text = self.homes.iter().fold(input.to_owned(), |text, home| {
            replace_ignore_case(&text, home, HOME, false)
        });
        text = redact_secrets(&text);
        self.users.iter().fold(text, |text, user| {
            replace_ignore_case(&text, user, USER, true)
        })
    }

    /// Redacted copy of a settings tree: values under secret-looking keys are replaced
    /// and every string, keys included, goes through [`Self::text`]
    #[must_use]
    pub fn value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.text(text)),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.value(item)).collect())
            }
            Value::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| {
                        let value = if is_secret_key(key.as_bytes()) {
                            Value::String(REDACTED.to_owned())
                        } else {
                            self.value(value)
                        };
                        (self.text(key), value)
                    })
                    .collect::<Map<_, _>>(),
            ),
            other => other.clone(),
        }
    }
}

fn is_secret_key(key: &[u8]) -> bool {
    let key = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|fragment| {
        key.windows(fragment.len())
            .any(|window| window == fragment.as_bytes())
    })
}

const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// Bytes that end an unquoted secret value
const fn ends_value(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(byte, b';' | b',' | b'&' | b'"' | b'\'' | b')' | b']' | b'}')
}

/// Replace every ASCII-case-insensitive occurrence of `needle`; with `whole_word`, only
/// occurrences not touching letters, digits or `_` on either side
fn replace_ignore_case(input: &str, needle: &str, with: &str, whole_word: bool) -> String {
    let hay = input.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return input.to_owned();
    }
    let mut out = Vec::with_capacity(hay.len());
    let mut copied = 0;
    let mut at: usize = 0;
    while let Some(window) = at
        .checked_add(needle.len())
        .and_then(|end| hay.get(at..end))
    {
        let end = at.saturating_add(needle.len());
        let bounded = !whole_word
            || (!at
                .checked_sub(1)
                .and_then(|before| hay.get(before))
                .is_some_and(|&byte| is_word_char(byte))
                && !hay.get(end).is_some_and(|&byte| is_word_char(byte)));
        if bounded && window.eq_ignore_ascii_case(needle) {
            out.extend_from_slice(hay.get(copied..at).unwrap_or_default());
            out.extend_from_slice(with.as_bytes());
            copied = end;
            at = end;
        } else {
            at = at.saturating_add(1);
        }
    }
    out.extend_from_slice(hay.get(copied..).unwrap_or_default());
    // Matches start and end on whole characters because `needle` is valid UTF-8
    String::from_utf8_lossy(&out).into_owned()
}

const fn is_word_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// Redact secret assignments, scheme credentials and long hex runs
fn redact_secrets(input: &str) -> String {
    let hay = input.as_bytes();
    let mut out = Vec::with_capacity(hay.len());
    let mut at = 0;
    while let Some(&byte) = hay.get(at) {
        if !is_word(byte) {
            out.push(byte);
            at = at.saturating_add(1);
            continue;
        }
        let word_end = scan(hay, at, is_word);
        let word = hay.get(at..word_end).unwrap_or_default();
        // `Token` is both a secret key and a scheme: try the assignment, then the scheme
        let value = is_secret_key(word)
            .then(|| assigned_value(hay, word_end))
            .flatten()
            .or_else(|| {
                is_scheme(word)
                    .then(|| scheme_credential(hay, word_end))
                    .flatten()
            });
        let Some((start, end)) = value else {
            push_masking_hex(&mut out, word);
            at = word_end;
            continue;
        };
        out.extend_from_slice(hay.get(at..start).unwrap_or_default());
        out.extend_from_slice(REDACTED.as_bytes());
        at = end;
    }
    // Cuts happen only at ASCII bytes, so the output stays valid UTF-8
    String::from_utf8_lossy(&out).into_owned()
}

fn scan(hay: &[u8], from: usize, keep: impl Fn(u8) -> bool) -> usize {
    hay.get(from..)
        .and_then(|rest| rest.iter().position(|&byte| !keep(byte)))
        .map_or(hay.len(), |offset| from.saturating_add(offset))
}

fn is_scheme(word: &[u8]) -> bool {
    AUTH_SCHEMES
        .iter()
        .any(|scheme| word.eq_ignore_ascii_case(scheme.as_bytes()))
}

/// Copy `word`, replacing each `-` or `_` separated part that is a long hex run
fn push_masking_hex(out: &mut Vec<u8>, word: &[u8]) {
    for chunk in word.split_inclusive(|&byte| is_separator(byte)) {
        let (part, separator) = match chunk.split_last() {
            Some((&last, part)) if is_separator(last) => (part, Some(last)),
            _ => (chunk, None),
        };
        out.extend_from_slice(if is_hex_secret(part) {
            REDACTED.as_bytes()
        } else {
            part
        });
        out.extend(separator);
    }
}

const fn is_separator(byte: u8) -> bool {
    byte == b'-' || byte == b'_'
}

fn is_hex_secret(word: &[u8]) -> bool {
    word.len() >= MIN_HEX_SECRET && word.iter().all(u8::is_ascii_hexdigit)
}

/// The value range after a secret key: optional closing quote, spaces, `=` or `:`,
/// spaces, then a quoted or bare value. A scheme value extends over its credential
fn assigned_value(hay: &[u8], key_end: usize) -> Option<(usize, usize)> {
    // Closing quotes, possibly escaped as in `{\"access_token\":\"...\"}` inside a
    // Debug-formatted string field
    let mut at = scan(hay, key_end, |byte| matches!(byte, b'"' | b'\'' | b'\\'));
    at = scan(hay, at, |byte| byte == b' ' || byte == b'\t');
    if !matches!(hay.get(at), Some(b'=' | b':')) {
        return None;
    }
    at = scan(hay, at.saturating_add(1), |byte| {
        byte == b' ' || byte == b'\t'
    });
    let escape_start = at;
    at = scan(hay, at, |byte| byte == b'\\');
    let escapes = at.saturating_sub(escape_start);
    let (start, end) = match hay.get(at) {
        Some(&quote @ (b'"' | b'\'')) => {
            let start = at.saturating_add(1);
            (start, quoted_end(hay, start, quote, escapes))
        }
        _ => (at, scan(hay, at, |byte| !ends_value(byte))),
    };
    if start == end {
        return None;
    }
    let value = hay.get(start..end).unwrap_or_default();
    let end = if is_scheme(value) {
        scheme_credential(hay, end).map_or(end, |(_, credential_end)| credential_end)
    } else {
        end
    };
    Some((start, end))
}

/// End of a quoted value opened by `escapes` backslashes and `quote`: the first `quote`
/// preceded by exactly as many backslashes, or the end of the line. Backslashes inside
/// the value stay part of it; an ambiguous close only redacts more
fn quoted_end(hay: &[u8], start: usize, quote: u8, escapes: usize) -> usize {
    let mut run: usize = 0;
    for (offset, &byte) in hay.get(start..).unwrap_or_default().iter().enumerate() {
        let at = start.saturating_add(offset);
        match byte {
            b'\n' => return at,
            b'\\' => run = run.saturating_add(1),
            _ if byte == quote && run == escapes => return at.saturating_sub(escapes),
            _ => run = 0,
        }
    }
    hay.len()
}

/// The credential after `Bearer`, `Basic` or `Token` and a space
fn scheme_credential(hay: &[u8], scheme_end: usize) -> Option<(usize, usize)> {
    if hay.get(scheme_end).is_none_or(|&byte| byte != b' ') {
        return None;
    }
    let start = scan(hay, scheme_end, |byte| byte == b' ');
    let end = scan(hay, start, |byte| !ends_value(byte));
    (end > start).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SESSION: &str = "0123456789abcdef0123456789ABCDEF";

    fn redactor() -> Redactor {
        Redactor::new(Some(Path::new("/home/alice")), ["alice"])
    }

    #[test]
    fn secret_assignments_are_redacted() {
        let cases = [
            (
                format!("Cookie: POESESSID={SESSION}; lang=en"),
                "Cookie: <redacted>; lang=en",
            ),
            (format!("POESESSID={SESSION}"), "POESESSID=<redacted>"),
            (
                "access_token=abc.def&x=1".to_owned(),
                "access_token=<redacted>&x=1",
            ),
            (
                r#"{"password": "hunter2"}"#.to_owned(),
                r#"{"password": "<redacted>"}"#,
            ),
            (
                "Authorization: Bearer abc123xyz".to_owned(),
                "Authorization: <redacted>",
            ),
            (
                "sent bearer abc123xyz now".to_owned(),
                "sent bearer <redacted> now",
            ),
            ("api-key = 'k3y'".to_owned(), "api-key = '<redacted>'"),
            (
                format!("session {SESSION} expired"),
                "session <redacted> expired",
            ),
            (
                "sent Token ghp_ExampleCredential123 now".to_owned(),
                "sent Token <redacted> now",
            ),
            (
                "token=abc Token def456".to_owned(),
                "token=<redacted> Token <redacted>",
            ),
            (
                format!("saved capture-{SESSION}_v2.txt"),
                "saved capture-<redacted>_v2.txt",
            ),
            (
                r#"body="{\"access_token\":\"tok_live\",\"n\":1}""#.to_owned(),
                r#"body="{\"access_token\":\"<redacted>\",\"n\":1}""#,
            ),
            (
                r#"password="prefix\\suffix" next"#.to_owned(),
                r#"password="<redacted>" next"#,
            ),
            (
                r#"body="{\"password\":\"pre\\\\fix\",\"pin\":\"\\\\lead\"}""#.to_owned(),
                r#"body="{\"password\":\"<redacted>\",\"pin\":\"\\\\lead\"}""#,
            ),
            (
                r#"body="{\"api_key\":\"\\\\lead\"}""#.to_owned(),
                r#"body="{\"api_key\":\"<redacted>\"}""#,
            ),
            (
                r#"raw="{\\\"token\\\": \\\"abc\\\"}""#.to_owned(),
                r#"raw="{\\\"token\\\": \\\"<redacted>\\\"}""#,
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(redactor().text(&input), expected, "input: {input}");
        }
    }

    #[test]
    fn harmless_text_is_untouched() {
        let text = "parsed 3 mods in 12 µs; no tokens left, game=poe2";
        assert_eq!(redactor().text(text), text);
    }

    #[test]
    fn home_paths_and_user_names_are_replaced() {
        let redactor = Redactor::new(Some(Path::new(r"C:\Users\Alice")), ["alice"]);
        assert_eq!(
            redactor.text(r"open C:\Users\Alice\AppData\x.log by ALICE, not alicebob"),
            r"open ~\AppData\x.log by <user>, not alicebob"
        );
        assert_eq!(
            redactor.text(r#"path: "C:\\Users\\Alice\\cfg""#),
            r#"path: "~\\cfg""#
        );
        assert_eq!(
            self::redactor().text("/home/alice/.config and /var/alice"),
            "~/.config and /var/<user>"
        );
    }

    #[test]
    fn short_or_missing_identities_are_ignored() {
        let redactor = Redactor::new(Some(Path::new("/")), ["a"]);
        assert_eq!(redactor.text("a /tmp/a"), "a /tmp/a");
    }

    #[test]
    fn settings_values_under_secret_keys_are_replaced() {
        let settings = json!({
            "schema": 3,
            "trade": { "poesessid": SESSION, "league": "Standard" },
            "accounts": [{ "oauth_refresh": "r", "name": "alice" }],
            "filter_path": "/home/alice/filters/main.filter",
        });
        assert_eq!(
            redactor().value(&settings),
            json!({
                "schema": 3,
                "trade": { "poesessid": REDACTED, "league": "Standard" },
                "accounts": [{ "oauth_refresh": REDACTED, "name": "<user>" }],
                "filter_path": "~/filters/main.filter",
            })
        );
    }
}
