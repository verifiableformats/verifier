//! Rules and the targets they look at.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::expr::Expr;

/// Who may change a rule or waive it at one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    /// Nobody waives it: physics, safety, the law of a country.
    Law,
    /// Only the pack's maintainers change it, for everyone.
    Craft,
    /// The owner of a work may waive it at one place, on record.
    Practice,
    /// A criterion the person approved for one work.
    Desire,
}

impl Strength {
    /// The strength as the rules file writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Strength::Law => "law",
            Strength::Craft => "craft",
            Strength::Practice => "practice",
            Strength::Desire => "desire",
        }
    }
}

impl fmt::Display for Strength {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A rule of a pack: where it looks, what must hold there, and the problem it reports when it does not.
#[derive(Clone, Debug)]
pub struct Rule {
    /// The rule's id, which is also the code of the problem it reports.
    pub id: String,
    /// Who may change or waive the rule.
    pub strength: Strength,
    /// Where the rule looks, as written in the rules file.
    pub target: String,
    /// The name of the phase the rule runs in.
    pub phase: String,
    /// What is wrong where the rule does not hold, in one plain sentence.
    pub says: String,
    /// Where the rule comes from.
    pub origin: String,
    pub(crate) selector: Selector,
    pub(crate) phase_index: usize,
    pub(crate) check: Expr,
}

impl Rule {
    /// The rule's check, as written in the rules file.
    pub fn check(&self) -> &str {
        self.check.source()
    }
}

/// Where a rule looks: the values a pattern selects, or every node located as a kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Selector {
    Pattern(Pattern),
    Kind(String),
}

impl Selector {
    /// Reads a rule's target: a kind written `pack:Kind`, or a pattern.
    pub fn parse(text: &str) -> Result<Self, String> {
        if is_kind(text) {
            Ok(Self::Kind(text.to_owned()))
        } else {
            Pattern::parse(text).map(Self::Pattern)
        }
    }
}

/// Whether a text names a kind: a pack id, a colon and a kind name that starts with a capital letter.
pub(crate) fn is_kind(text: &str) -> bool {
    split_kind(text).is_some()
}

/// A kind's pack id and name, when the text names a kind.
pub(crate) fn split_kind(text: &str) -> Option<(&str, &str)> {
    let (pack, name) = text.split_once(':')?;
    let pack_ok = is_pack_id(pack);
    let name_ok = name.starts_with(|c: char| c.is_ascii_uppercase()) && name.chars().all(|c| c.is_ascii_alphanumeric());
    (pack_ok && name_ok).then_some((pack, name))
}

/// Whether a text is a pack id: one word of small letters, digits and single hyphens that starts with a letter, with
/// for a community pack its publisher's name and a dot before it.
pub(crate) fn is_pack_id(text: &str) -> bool {
    let word = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && !part.ends_with('-')
            && !part.contains("--")
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    let (publisher, area) = match text.split_once('.') {
        Some((publisher, area)) => (Some(publisher), area),
        None => (None, text),
    };
    publisher.is_none_or(word) && word(area) && area.starts_with(|c: char| c.is_ascii_lowercase())
}

/// A segment of a pattern: one field or item, or every one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Segment {
    Key(String),
    Any,
}

/// A JSON Pointer in which a segment `*` matches every item of a list or every field of an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pattern {
    segments: Vec<Segment>,
}

/// A value a pattern selects, with where it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node<'a> {
    /// The JSON Pointer of the value.
    pub pointer: String,
    /// The texts the wildcards matched, in order: a field name, or an item's position.
    pub path: Vec<String>,
    /// The position in the last list a wildcard matched, or -1.
    pub index: i64,
    /// The value itself.
    pub value: &'a Value,
}

impl Pattern {
    /// Reads a pattern. The empty text is the whole file.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self { segments: Vec::new() });
        }
        let Some(rest) = text.strip_prefix('/') else {
            return Err(format!("the pattern {text:?} does not start with /"));
        };
        let segments = rest
            .split('/')
            .map(|segment| {
                if segment == "*" {
                    Segment::Any
                } else {
                    Segment::Key(segment.replace("~1", "/").replace("~0", "~"))
                }
            })
            .collect();
        Ok(Self { segments })
    }

    /// Whether the pattern has no wildcard, so that it selects one value at most.
    pub fn is_plain(&self) -> bool {
        self.segments.iter().all(|segment| matches!(segment, Segment::Key(_)))
    }

    /// Every value the pattern selects in `root`, in the order of the file: list items by position, object fields
    /// by name.
    pub fn select<'a>(&self, root: &'a Value) -> Vec<Node<'a>> {
        let mut nodes = vec![Node {
            pointer: String::new(),
            path: Vec::new(),
            index: -1,
            value: root,
        }];
        for segment in &self.segments {
            let mut next = Vec::new();
            for node in nodes {
                match segment {
                    Segment::Key(key) => {
                        let child = match node.value {
                            Value::Object(map) => map.get(key),
                            Value::Array(items) => key.parse::<usize>().ok().and_then(|at| items.get(at)),
                            _ => None,
                        };
                        if let Some(value) = child {
                            next.push(Node {
                                pointer: format!("{}/{}", node.pointer, escape(key)),
                                value,
                                ..node
                            });
                        }
                    }
                    Segment::Any => match node.value {
                        Value::Array(items) => {
                            for (at, value) in items.iter().enumerate() {
                                let mut path = node.path.clone();
                                path.push(at.to_string());
                                next.push(Node {
                                    pointer: format!("{}/{at}", node.pointer),
                                    path,
                                    index: i64::try_from(at).unwrap_or(i64::MAX),
                                    value,
                                });
                            }
                        }
                        Value::Object(map) => {
                            for (key, value) in map {
                                let mut path = node.path.clone();
                                path.push(key.clone());
                                next.push(Node {
                                    pointer: format!("{}/{}", node.pointer, escape(key)),
                                    path,
                                    index: node.index,
                                    value,
                                });
                            }
                        }
                        _ => {}
                    },
                }
            }
            nodes = next;
        }
        nodes
    }
}

/// A field name as a JSON Pointer writes it.
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pointers(pattern: &str, root: &Value) -> Vec<String> {
        Pattern::parse(pattern)
            .unwrap()
            .select(root)
            .into_iter()
            .map(|node| node.pointer)
            .collect()
    }

    #[test]
    fn the_empty_pattern_is_the_whole_file() {
        let root = json!({"a": 1});
        let nodes = Pattern::parse("").unwrap().select(&root);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].pointer, "");
        assert_eq!(nodes[0].index, -1);
    }

    #[test]
    fn a_pattern_must_start_with_a_slash() {
        assert!(Pattern::parse("steps/*").is_err());
    }

    #[test]
    fn wildcards_match_items_and_fields_in_file_order() {
        let root = json!({"steps": [{"p": [1, 2]}, {"p": [3]}], "data": {"b": 1, "a": 2}});
        assert_eq!(
            pointers("/steps/*/p/*", &root),
            ["/steps/0/p/0", "/steps/0/p/1", "/steps/1/p/0"]
        );
        assert_eq!(pointers("/data/*", &root), ["/data/a", "/data/b"]);
    }

    #[test]
    fn a_number_selects_an_item_and_escapes_are_read() {
        let root = json!({"steps": [10, 20], "a/b": {"c~d": true}});
        assert_eq!(pointers("/steps/1", &root), ["/steps/1"]);
        assert_eq!(pointers("/a~1b/c~0d", &root), ["/a~1b/c~0d"]);
        assert_eq!(pointers("/steps/2", &root), Vec::<String>::new());
        assert_eq!(pointers("/missing/*", &root), Vec::<String>::new());
    }

    #[test]
    fn a_target_is_a_kind_or_a_pattern() {
        assert_eq!(
            Selector::parse("food:MenuItem"),
            Ok(Selector::Kind("food:MenuItem".into()))
        );
        assert!(matches!(Selector::parse("/items/*"), Ok(Selector::Pattern(_))));
        assert!(matches!(Selector::parse(""), Ok(Selector::Pattern(_))));
        assert!(Selector::parse("food:menuItem").is_err());
        assert_eq!(split_kind("app-ui:Screen2"), Some(("app-ui", "Screen2")));
        assert_eq!(split_kind("maria.sushi:Roll"), Some(("maria.sushi", "Roll")));
        assert_eq!(split_kind("2b-studio.app:Screen"), Some(("2b-studio.app", "Screen")));
        for text in [
            "Food:Item",
            "food:",
            ":Item",
            "food-:Item",
            "food:Item:x",
            "food::Item",
            "a.b.c:Item",
            ".food:Item",
            "maria.:Item",
            "maria.2sushi:Item",
            "-maria.sushi:Item",
        ] {
            assert_eq!(split_kind(text), None, "{text}");
        }
    }

    #[test]
    fn a_plain_pattern_has_no_wildcard() {
        assert!(Pattern::parse("/uses").unwrap().is_plain());
        assert!(Pattern::parse("").unwrap().is_plain());
        assert!(!Pattern::parse("/uses/*").unwrap().is_plain());
    }

    #[test]
    fn path_and_index_follow_the_wildcards() {
        let root = json!({"groups": {"g": {"members": ["x", "y"]}}});
        let nodes = Pattern::parse("/groups/*/members/*").unwrap().select(&root);
        assert_eq!(nodes[1].path, ["g", "1"]);
        assert_eq!(nodes[1].index, 1);
    }
}
