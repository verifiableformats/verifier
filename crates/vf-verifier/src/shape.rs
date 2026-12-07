//! The shape layer: a JSON Schema the whole file meets before any rule runs.

use jsonschema::Validator;
use serde_json::Value;

/// A compiled JSON Schema.
#[derive(Debug)]
pub(crate) struct Shape {
    validator: Validator,
}

/// Where a file breaks its schema and how.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Mismatch {
    pub location: String,
    pub detail: String,
}

impl Shape {
    /// Compiles a schema. Only references inside the schema resolve: a pack is checked offline.
    pub fn new(schema: &Value) -> Result<Self, String> {
        jsonschema::validator_for(schema)
            .map(|validator| Self { validator })
            .map_err(|error| error.to_string())
    }

    /// Every place the value breaks the schema, sorted by location and then by detail, without repeats.
    pub fn mismatches(&self, value: &Value) -> Vec<Mismatch> {
        let mut found: Vec<Mismatch> = self
            .validator
            .iter_errors(value)
            .map(|error| Mismatch {
                location: error.instance_path().to_string(),
                detail: error.to_string(),
            })
            .collect();
        found.sort();
        found.dedup();
        found
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn mismatches_are_sorted_by_location() {
        let shape = Shape::new(&json!({
            "type": "object",
            "properties": {"b": {"type": "string"}, "a": {"type": "integer"}}
        }))
        .unwrap();
        let found = shape.mismatches(&json!({"b": 1, "a": "x"}));
        let locations: Vec<_> = found.iter().map(|m| m.location.as_str()).collect();
        assert_eq!(locations, ["/a", "/b"]);
        assert_eq!(shape.mismatches(&json!({"a": 1})), Vec::new());
    }

    #[test]
    fn a_reference_outside_the_schema_is_refused() {
        assert!(Shape::new(&json!({"$ref": "https://example.com/other.json"})).is_err());
    }
}
