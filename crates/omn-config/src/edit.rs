//! Pure surgical JSONC edits: replace one leaf value or insert a missing dotted key.

use serde_json::Value;

/// Replace the value of the dotted `path` in `text` with `value`, or insert the missing key.
///
/// Every byte outside the replaced value or the inserted key stays untouched. Missing parent
/// objects are created as one compact JSON object. Malformed JSONC, a non-object root and a path
/// through a non-object parent all return `None`.
pub fn set_path(text: &str, path: &str, value: &Value) -> Option<String> {
    let segments: Vec<&str> = path.split('.').filter(|segment| !segment.is_empty()).collect();
    if segments.is_empty() {
        return None;
    }
    let normalized = omn_theme::jsonc::normalize(text);
    serde_json::from_str::<Value>(&normalized).ok()?;
    let root = Parser::new(text).parse_root()?;
    if root.object.is_none() {
        return None;
    }
    apply_object(&root, text, &segments, value)
}

fn apply_object(node: &Node, text: &str, segments: &[&str], value: &Value) -> Option<String> {
    let members = node.object.as_ref()?;
    let key = *segments.first()?;
    if let Some(member) = members.iter().find(|member| member.key == key) {
        if segments.len() == 1 {
            let rendered = serde_json::to_string(value).ok()?;
            return Some(format!(
                "{}{}{}",
                &text[..member.value.start],
                rendered,
                &text[member.value.end..]
            ));
        }
        return apply_object(&member.value, text, &segments[1..], value);
    }

    // The key is missing here, so the rest of the path is one new nested value.
    let mut nested = value.clone();
    for segment in segments[1..].iter().rev() {
        let mut map = serde_json::Map::new();
        map.insert((*segment).to_owned(), nested);
        nested = Value::Object(map);
    }
    let rendered = serde_json::to_string(&nested).ok()?;
    let key = serde_json::to_string(key).ok()?;
    let pair = format!("{key}:{rendered}");
    let close = node.end.checked_sub(1)?;
    let insert = if members.is_empty() {
        pair
    } else {
        let last_end = members.last()?.value.end;
        let after = skip_trivia(text.as_bytes(), last_end)?;
        if text.as_bytes().get(after) == Some(&b',') {
            pair
        } else {
            format!(", {pair}")
        }
    };
    Some(format!("{}{}{}", &text[..close], insert, &text[close..]))
}

struct Node {
    start: usize,
    end: usize,
    object: Option<Vec<Member>>,
}

struct Member {
    key: String,
    value: Node,
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
        }
    }

    fn parse_root(&self) -> Option<Node> {
        let start = skip_trivia(self.bytes, 0)?;
        let (node, end) = self.parse_value(start)?;
        let end = skip_trivia(self.bytes, end)?;
        (end == self.bytes.len()).then_some(node)
    }

    fn parse_value(&self, at: usize) -> Option<(Node, usize)> {
        let at = skip_trivia(self.bytes, at)?;
        match *self.bytes.get(at)? {
            b'{' => self.parse_object(at),
            b'[' => self.parse_array(at),
            b'"' => {
                let (_, end) = self.parse_string(at)?;
                Some((
                    Node {
                        start: at,
                        end,
                        object: None,
                    },
                    end,
                ))
            }
            _ => {
                let mut end = at;
                while let Some(&byte) = self.bytes.get(end) {
                    if byte.is_ascii_whitespace()
                        || matches!(byte, b',' | b']' | b'}' | b'/')
                    {
                        break;
                    }
                    end += 1;
                }
                (end > at).then_some((
                    Node {
                        start: at,
                        end,
                        object: None,
                    },
                    end,
                ))
            }
        }
    }

    fn parse_object(&self, open: usize) -> Option<(Node, usize)> {
        let mut members = Vec::new();
        let mut at = skip_trivia(self.bytes, open + 1)?;
        if self.bytes.get(at) == Some(&b'}') {
            let end = at + 1;
            return Some((
                Node {
                    start: open,
                    end,
                    object: Some(members),
                },
                end,
            ));
        }
        loop {
            if self.bytes.get(at) != Some(&b'"') {
                return None;
            }
            let (key, after_key) = self.parse_string(at)?;
            at = skip_trivia(self.bytes, after_key)?;
            if self.bytes.get(at) != Some(&b':') {
                return None;
            }
            let (value, after_value) = self.parse_value(at + 1)?;
            members.push(Member { key, value });
            at = skip_trivia(self.bytes, after_value)?;
            match self.bytes.get(at) {
                Some(b',') => {
                    at = skip_trivia(self.bytes, at + 1)?;
                    if self.bytes.get(at) == Some(&b'}') {
                        let end = at + 1;
                        return Some((
                            Node {
                                start: open,
                                end,
                                object: Some(members),
                            },
                            end,
                        ));
                    }
                }
                Some(b'}') => {
                    let end = at + 1;
                    return Some((
                        Node {
                            start: open,
                            end,
                            object: Some(members),
                        },
                        end,
                    ));
                }
                _ => return None,
            }
        }
    }

    fn parse_array(&self, open: usize) -> Option<(Node, usize)> {
        let mut at = skip_trivia(self.bytes, open + 1)?;
        if self.bytes.get(at) == Some(&b']') {
            let end = at + 1;
            return Some((
                Node {
                    start: open,
                    end,
                    object: None,
                },
                end,
            ));
        }
        loop {
            let (_, after_value) = self.parse_value(at)?;
            at = skip_trivia(self.bytes, after_value)?;
            match self.bytes.get(at) {
                Some(b',') => {
                    at = skip_trivia(self.bytes, at + 1)?;
                    if self.bytes.get(at) == Some(&b']') {
                        let end = at + 1;
                        return Some((
                            Node {
                                start: open,
                                end,
                                object: None,
                            },
                            end,
                        ));
                    }
                }
                Some(b']') => {
                    let end = at + 1;
                    return Some((
                        Node {
                            start: open,
                            end,
                            object: None,
                        },
                        end,
                    ));
                }
                _ => return None,
            }
        }
    }

    fn parse_string(&self, open: usize) -> Option<(String, usize)> {
        let mut at = open + 1;
        loop {
            match *self.bytes.get(at)? {
                b'\\' => at += 2,
                b'"' => {
                    let end = at + 1;
                    let decoded = serde_json::from_str::<String>(&self.text[open..end]).ok()?;
                    return Some((decoded, end));
                }
                byte if byte < 0x20 => return None,
                _ => at += 1,
            }
        }
    }
}

fn skip_trivia(bytes: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        let Some(&byte) = bytes.get(at) else {
            return Some(at);
        };
        match byte {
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn preserves_comments_strings_and_trailing_commas() {
        let text = "{\n  // \"thick_borders\": true stays a comment\n  \"note\": \"\\\"thick_borders\\\": true\",\n  \"thick_borders\": true,\n}\n";
        let out = set_path(text, "thick_borders", &json!(false)).expect("an edit");
        assert_eq!(
            out,
            "{\n  // \"thick_borders\": true stays a comment\n  \"note\": \"\\\"thick_borders\\\": true\",\n  \"thick_borders\": false,\n}\n"
        );
    }

    #[test]
    fn replaces_nested_dotted_path() {
        let text = "{\n  \"monitors\": {\n    // keep\n    \"mode\": \"all\",\n    \"selected\": [\"DP-1\"]\n  }\n}\n";
        let out = set_path(text, "monitors.mode", &json!("selected")).expect("an edit");
        assert_eq!(
            out,
            "{\n  \"monitors\": {\n    // keep\n    \"mode\": \"selected\",\n    \"selected\": [\"DP-1\"]\n  }\n}\n"
        );
    }

    #[test]
    fn inserts_missing_leaf_into_existing_parent() {
        let text = "{\n  \"monitors\": {\n    \"mode\": \"all\"\n  }\n}\n";
        let out = set_path(text, "monitors.selected", &json!(["DP-1"])).expect("an edit");
        let value: Value = serde_json::from_str(&omn_theme::jsonc::normalize(&out)).unwrap();
        assert_eq!(value["monitors"]["selected"], json!(["DP-1"]));
        assert!(out.contains("\"mode\": \"all\""), "{out}");
    }

    #[test]
    fn inserts_after_a_trailing_comma_without_doubling_it() {
        let text = "{\n  \"a\": 1,\n}\n";
        let out = set_path(text, "b", &json!(2)).expect("an edit");
        let value: Value = serde_json::from_str(&omn_theme::jsonc::normalize(&out)).unwrap();
        assert_eq!(value, json!({"a": 1, "b": 2}));
        assert_eq!(out.matches(',').count(), 1, "{out}");
    }

    #[test]
    fn creates_missing_parent_with_compact_json() {
        let text = "{\n  // keep\n  \"other\": true\n}\n";
        let out = set_path(text, "monitors.selected", &json!(["DP-1"])).expect("an edit");
        let value: Value = serde_json::from_str(&omn_theme::jsonc::normalize(&out)).unwrap();
        assert_eq!(value["monitors"], json!({"selected": ["DP-1"]}));
        assert!(out.contains("// keep"), "{out}");
    }

    #[test]
    fn ignores_keys_inside_strings_and_comments() {
        let text = "{ /* \"x\": 1 */ \"note\": \"\\\"x\\\": 1\", \"x\": 2 }";
        let out = set_path(text, "x", &json!(3)).expect("an edit");
        assert_eq!(out, "{ /* \"x\": 1 */ \"note\": \"\\\"x\\\": 1\", \"x\": 3 }");
    }

    #[test]
    fn malformed_input_returns_none() {
        assert_eq!(set_path("{", "a", &json!(1)), None);
        assert_eq!(set_path("{\"a\": 1", "a", &json!(1)), None);
        assert_eq!(set_path("{\"a\": 1} trailing", "a", &json!(1)), None);
    }

    #[test]
    fn non_object_root_returns_none() {
        assert_eq!(set_path("[1, 2]", "a", &json!(1)), None);
        assert_eq!(set_path("\"x\"", "a", &json!(1)), None);
    }

    #[test]
    fn nested_non_object_parent_returns_none() {
        let text = "{\"monitors\": \"all\"}";
        assert_eq!(set_path(text, "monitors.mode", &json!("selected")), None);
    }
}
