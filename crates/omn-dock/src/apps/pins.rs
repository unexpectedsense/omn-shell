//! The pin toggle's text edit: the `pinnedApps` array alone, in place.
//!
//! A press that pins or unpins an app rewrites `dock.jsonc`, and the file is the user's: its
//! comments, its key order and every other key must survive, so only the array's own `[`..`]` span
//! is replaced. [`replace_pins`] is a pure byte scanner over the text — no file, no clock, no
//! environment — and [`Pins`] is the seam the menu toggles through; the file board behind it lives
//! in `runtime/pins.rs` and lands with Task 8.

use std::io;

use serde_json::Value;

use super::Pin;

/// The key the edit replaces, as it is written in the file.
const KEY: &str = "\"pinnedApps\"";

/// What the menu asks of the pin board: pin the app, or unpin it when it is already pinned.
///
/// The menu owns no file and reads none; the board behind this trait does the write, so a press
/// only ever hands over one [`Pin`].
#[allow(dead_code)] // Task 9's menu is the first caller.
pub(crate) trait Pins: Send + Sync {
    /// Toggle `pin`, returning whether the app is pinned afterwards.
    fn toggle(&self, pin: &Pin) -> io::Result<bool>;
}

/// `text` with only the `pinnedApps` array replaced by `pins`, or `None` when the file has no such
/// key or its value is not a well-formed array.
///
/// The text before the array's `[` and after its `]` stays byte for byte, so every comment, the
/// key order and the comma after the array survive. A key spelled inside a string or a comment is
/// not the key, a bracket inside one does not move the depth, and comments do not nest.
#[allow(dead_code)] // Task 8's file board is the first caller.
pub(crate) fn replace_pins(text: &str, pins: &[Pin]) -> Option<String> {
    let bytes = text.as_bytes();
    let key = key_at(bytes)?;
    let colon = trivia_end(bytes, key + KEY.len())?;
    if bytes.get(colon) != Some(&b':') {
        return None;
    }
    let open = trivia_end(bytes, colon + 1)?;
    if bytes.get(open) != Some(&b'[') {
        return None;
    }
    let close = array_end(bytes, open)?;
    Some(format!(
        "{}{}{}",
        &text[..open],
        render(pins),
        &text[close + 1..]
    ))
}

/// The byte index of the `"pinnedApps"` key's opening quote, if the file has one.
fn key_at(bytes: &[u8]) -> Option<usize> {
    for (at, byte) in Scan::new(bytes, 0) {
        // `Scan` yields a string's opening quote but none of its content, so a value may spell the
        // key without becoming it: only the `:` that follows decides.
        if byte == b'"'
            && bytes[at..].starts_with(KEY.as_bytes())
            && trivia_end(bytes, at + KEY.len()).is_some_and(|next| bytes.get(next) == Some(&b':'))
        {
            return Some(at);
        }
    }
    None
}

/// The first byte at or after `from` that is neither whitespace nor a comment, or `None` when the
/// text ends first — an unterminated block comment is not trivia that hides a value.
fn trivia_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        match bytes.get(at)? {
            b' ' | b'\t' | b'\n' | b'\r' => at += 1,
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at += 2;
                while bytes.get(at).is_some_and(|&byte| byte != b'\n') {
                    at += 1;
                }
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at += 2;
                loop {
                    match bytes.get(at) {
                        None => return None,
                        Some(b'*') if bytes.get(at + 1) == Some(&b'/') => {
                            at += 2;
                            break;
                        }
                        Some(_) => at += 1,
                    }
                }
            }
            _ => return Some(at),
        }
    }
}

/// The byte index of the `]` that closes the array whose `[` sits at `open`, counting only the
/// brackets in `Normal` so a nested array or a string's bracket cannot end it early.
fn array_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, byte) in Scan::new(bytes, open) {
        match byte {
            b'[' => depth += 1,
            b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The replacement array: one line, the entries in order, ready to sit between the preserved bytes.
fn render(pins: &[Pin]) -> String {
    let entries: Vec<String> = pins.iter().map(entry).collect();
    format!("[{}]", entries.join(","))
}

/// One `{"id":...}` or `{"id":...,"cmd":...}` entry. The keys are written by hand because a
/// `serde_json` map sorts them, and `id` must stay first.
fn entry(pin: &Pin) -> String {
    match &pin.cmd {
        Some(cmd) => format!("{{\"id\":{},\"cmd\":{}}}", quoted(&pin.id), quoted(cmd)),
        None => format!("{{\"id\":{}}}", quoted(&pin.id)),
    }
}

/// `text` as a JSON string, with `serde_json`'s escaping. Serializing a `str` cannot fail.
fn quoted(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// The four states a byte can be in. A quote, a bracket and the key only count in `Normal`; a line
/// comment ends at a newline, a block comment at `*/` (they do not nest), and a backslash escapes
/// the next byte inside a string.
#[derive(Clone, Copy)]
enum State {
    Normal,
    LineComment,
    BlockComment,
    String,
}

/// The bytes outside strings and comments, in order, as `(index, byte)`.
///
/// A span is skipped whole the moment it opens, so the walk is always `Normal` between two
/// yielded bytes: the caller sees no bracket, no quote and no key from inside one.
struct Scan<'a> {
    bytes: &'a [u8],
    state: State,
    at: usize,
}

impl<'a> Scan<'a> {
    /// A scan of `bytes`, starting at the byte index `from`.
    fn new(bytes: &'a [u8], from: usize) -> Self {
        Self {
            bytes,
            state: State::Normal,
            at: from,
        }
    }
}

impl Iterator for Scan<'_> {
    type Item = (usize, u8);

    fn next(&mut self) -> Option<(usize, u8)> {
        loop {
            let at = self.at;
            let byte = *self.bytes.get(at)?;
            match self.state {
                State::Normal => match byte {
                    b'"' => {
                        self.state = State::String;
                        self.at += 1;
                        return Some((at, byte));
                    }
                    b'/' if self.bytes.get(at + 1) == Some(&b'/') => {
                        self.state = State::LineComment;
                        self.at += 2;
                    }
                    b'/' if self.bytes.get(at + 1) == Some(&b'*') => {
                        self.state = State::BlockComment;
                        self.at += 2;
                    }
                    _ => {
                        self.at += 1;
                        return Some((at, byte));
                    }
                },
                State::String => {
                    // A backslash takes the next byte with it, whatever it is, so `\"` does not
                    // close the string.
                    self.at += if byte == b'\\' { 2 } else { 1 };
                    if byte == b'"' {
                        self.state = State::Normal;
                    }
                }
                State::LineComment => {
                    self.at += 1;
                    if byte == b'\n' {
                        self.state = State::Normal;
                    }
                }
                State::BlockComment => {
                    self.at += 1;
                    if byte == b'*' && self.bytes.get(self.at) == Some(&b'/') {
                        self.at += 1;
                        self.state = State::Normal;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn pin(id: &str, cmd: Option<&str>) -> Pin {
        Pin {
            id: id.to_owned(),
            cmd: cmd.map(str::to_owned),
        }
    }

    #[test]
    fn the_array_alone_is_replaced_and_every_comment_survives() {
        let text = "{\n  // before\n  \"pinnedApps\": [\n    { \"id\": \"old\" } // gone\n  ],\n  /* after */ \"theme\": \"dark\"\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).expect("a key");
        assert!(out.contains("// before"), "{out}");
        assert!(out.contains("/* after */"), "{out}");
        assert!(!out.contains("old"), "{out}");
        assert!(out.contains("\"theme\": \"dark\""), "{out}");
        assert_eq!(out.matches("\"pinnedApps\"").count(), 1, "{out}");
    }

    #[test]
    fn a_key_inside_a_string_or_a_comment_is_not_the_key() {
        let text = "{\n  // \"pinnedApps\": [1]\n  \"note\": \"pinnedApps: [2]\",\n  \"pinnedApps\": []\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).unwrap();
        assert!(out.contains("// \"pinnedApps\": [1]"));
        assert!(out.contains("\"note\": \"pinnedApps: [2]\""));
        assert!(out.contains("\"pinnedApps\": [{\"id\":\"new\"}]"));
    }

    #[test]
    fn a_file_without_the_key_is_not_edited() {
        assert_eq!(replace_pins("{\"theme\":\"dark\"}", &[]), None);
    }

    #[test]
    fn a_trailing_comma_after_the_array_survives_and_a_cmd_renders() {
        let text =
            "{\n  \"pinnedApps\": [\n    { \"id\": \"old\" }\n  ],\n  \"theme\": \"dark\",\n}\n";
        let out = replace_pins(text, &[pin("new", Some("sh -c hi"))]).unwrap();
        assert!(
            out.contains("\"pinnedApps\": [{\"id\":\"new\",\"cmd\":\"sh -c hi\"}]"),
            "{out}"
        );
        assert!(
            out.contains("],\n  \"theme\": \"dark\",\n}"),
            "the comma after the array stays: {out}"
        );
    }

    #[test]
    fn a_bracket_inside_a_string_in_the_array_does_not_close_it() {
        let text = "{\n  \"pinnedApps\": [\n    { \"id\": \"a[b]c\" },\n    { \"id\": \"d\" }\n  ],\n  \"theme\": \"dark\"\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).unwrap();
        assert_eq!(
            out,
            "{\n  \"pinnedApps\": [{\"id\":\"new\"}],\n  \"theme\": \"dark\"\n}\n"
        );
    }

    #[test]
    fn a_block_comment_does_not_nest() {
        // It ends at the first `*/`, so the key after it is not hidden inside an "outer" comment.
        let text = "/* a /* b */\n\"pinnedApps\": []\n";
        let out = replace_pins(text, &[pin("new", None)]).expect("the key after the comment");
        assert_eq!(out, "/* a /* b */\n\"pinnedApps\": [{\"id\":\"new\"}]\n");
    }

    #[test]
    fn a_doubled_backslash_does_not_escape_the_closing_quote() {
        let text = r#"{"pinnedApps": [{"id": "a\\"}, {"id": "b]"}], "theme": "dark"}"#;
        let out = replace_pins(text, &[pin("new", None)]).expect("the key");
        assert_eq!(
            out,
            "{\"pinnedApps\": [{\"id\":\"new\"}], \"theme\": \"dark\"}"
        );
    }

    #[test]
    fn a_second_edit_changes_nothing() {
        // The rendered array must be a value the same scanner can find again.
        let text = "{\n  \"pinnedApps\": [{\"id\": \"old\"}],\n  \"theme\": \"dark\"\n}\n";
        let pins = [pin("a", None), pin("b", Some("sh -c hi"))];
        let once = replace_pins(text, &pins).expect("the key");
        assert_eq!(replace_pins(&once, &pins).as_deref(), Some(once.as_str()));
    }

    #[test]
    fn only_the_exact_key_counts() {
        let text = "{\"pinnedAppsExtra\": [], \"note\": \"pinnedApps\", \"pinnedApps\": []}";
        let out = replace_pins(text, &[pin("new", None)]).expect("the exact key");
        assert_eq!(
            out,
            "{\"pinnedAppsExtra\": [], \"note\": \"pinnedApps\", \"pinnedApps\": [{\"id\":\"new\"}]}"
        );
    }

    #[test]
    fn an_escaped_quote_does_not_close_its_string() {
        let text = r#"{"pinnedApps": [{"id": "a\"b]"}, {"id": "c"}], "theme": "dark"}"#;
        let out = replace_pins(text, &[pin("new", None)]).expect("the key");
        assert_eq!(
            out,
            "{\"pinnedApps\": [{\"id\":\"new\"}], \"theme\": \"dark\"}"
        );
    }

    #[test]
    fn a_nested_array_does_not_close_the_list() {
        let text = "{\"pinnedApps\": [[1, [2]], {\"id\": \"x\"}],\n  \"theme\": \"dark\"\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).expect("the key");
        assert_eq!(
            out,
            "{\"pinnedApps\": [{\"id\":\"new\"}],\n  \"theme\": \"dark\"\n}\n"
        );
    }

    #[test]
    fn an_empty_list_renders_an_empty_array() {
        let text = "{\"pinnedApps\": [{\"id\": \"a\"}]}";
        assert_eq!(
            replace_pins(text, &[]).as_deref(),
            Some("{\"pinnedApps\": []}")
        );
    }

    #[test]
    fn a_comment_between_the_key_and_its_array_is_trivia() {
        let text = "{\n  \"pinnedApps\" /* the row */ : // the list\n  [{\"id\": \"old\"}],\n  \"theme\": \"dark\"\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).expect("the key");
        assert_eq!(
            out,
            "{\n  \"pinnedApps\" /* the row */ : // the list\n  [{\"id\":\"new\"}],\n  \"theme\": \"dark\"\n}\n"
        );
    }

    #[test]
    fn a_comment_marker_inside_a_string_is_not_a_comment() {
        let text = "{\n  \"note\": \"https://example.test/a\",\n  \"pinnedApps\": []\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).expect("the key after the string");
        assert_eq!(
            out,
            "{\n  \"note\": \"https://example.test/a\",\n  \"pinnedApps\": [{\"id\":\"new\"}]\n}\n"
        );
    }

    #[test]
    fn a_quote_inside_a_comment_does_not_open_a_string() {
        // One unbalanced quote in the line comment: a scanner that let it open a string would
        // swallow the key on the next line and find nothing.
        let text = "{\n  // a \" quote\n  \"pinnedApps\": []\n}\n";
        let out = replace_pins(text, &[pin("new", None)]).expect("the key after the comment");
        assert_eq!(
            out,
            "{\n  // a \" quote\n  \"pinnedApps\": [{\"id\":\"new\"}]\n}\n"
        );
    }

    #[test]
    fn a_malformed_value_is_not_edited() {
        for text in [
            "{}",
            "{\"pinnedApps\": 3}",
            "{\"pinnedApps\": {}}",
            "{\"pinnedApps\" []}",
            "{\"pinnedApps\": [",
            "{\"pinnedApps\": [{\"id\": \"a\"} /* ] */ }",
            "{\"pinnedApps\": [{\"id\": \"a] }",
            "{\"pinnedApps\": /* [{\"id\": \"a\"}] }",
            "\"pinnedApps\"",
        ] {
            assert_eq!(replace_pins(text, &[pin("new", None)]), None, "{text}");
        }
    }

    #[test]
    fn multibyte_ids_and_commands_round_trip_through_json() {
        let text = "{\n  // une note\n  \"pinnedApps\": [],\n  \"note\": \"é\"\n}\n";
        let escaped = pin("org.example.déux", Some("sh -c \"printf 'é\\n'\""));
        let out = replace_pins(text, &[escaped.clone(), pin("工具", None)]).expect("the key");

        assert!(out.contains("// une note"), "{out}");
        assert!(out.contains("\"note\": \"é\""), "{out}");

        let plain = omn_theme::jsonc::normalize(&out);
        let value: Value = serde_json::from_str(&plain).expect("the edit leaves valid JSON");
        let entries = value["pinnedApps"].as_array().expect("an array");
        assert_eq!(entries.len(), 2, "{out}");
        assert_eq!(entries[0]["id"], Value::String(escaped.id.clone()));
        assert_eq!(
            entries[0]["cmd"],
            Value::String("sh -c \"printf 'é\\n'\"".to_owned())
        );
        assert_eq!(entries[1]["id"], Value::String("工具".to_owned()));
        assert_eq!(entries[1]["cmd"], Value::Null, "no cmd, no key");
    }
}
