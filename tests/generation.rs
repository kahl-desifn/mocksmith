//! Generated data must match the schema it came from, and be reproducible.

use mocksmith::fake::{self, Rng};
use mocksmith::validate;
use serde_json::json;

const SCHEMA: fn() -> serde_json::Value = || {
    json!({
        "type": "object",
        "required": ["id", "email", "name", "tags"],
        "properties": {
            "id": {"type": "integer", "minimum": 1},
            "email": {"type": "string", "format": "email"},
            "name": {"type": "string", "minLength": 3, "maxLength": 20},
            "tags": {"type": "array", "minItems": 2, "items": {"type": "string"}},
            "status": {"type": "string", "enum": ["new", "active", "closed"]},
            "score": {"type": "number"},
            "active": {"type": "boolean"},
            "created": {"type": "string", "format": "date-time"}
        }
    })
};

#[test]
fn a_thousand_generated_objects_all_match_the_schema() {
    let schema = SCHEMA();
    let mut rng = Rng::new(11);
    for _ in 0..1000 {
        let value = fake::value(&schema, &mut rng);
        let problems = validate::errors(&schema, &value);
        assert!(
            problems.is_empty(),
            "generated {value} failed: {problems:?}"
        );
    }
}

#[test]
fn the_same_seed_generates_the_same_object() {
    let schema = SCHEMA();
    let first = fake::value(&schema, &mut Rng::new(5));
    let second = fake::value(&schema, &mut Rng::new(5));
    assert_eq!(first, second);
    let other = fake::value(&schema, &mut Rng::new(6));
    assert_ne!(first, other);
}

#[test]
fn an_enum_only_produces_its_own_values() {
    let schema = json!({"type": "string", "enum": ["a", "b"]});
    let mut rng = Rng::new(3);
    for _ in 0..100 {
        let value = fake::value(&schema, &mut rng);
        assert!(value == json!("a") || value == json!("b"), "got {value}");
    }
}

#[test]
fn the_validator_catches_what_it_claims_to() {
    let schema = SCHEMA();
    let bad = json!({"id": "not a number", "email": "nope", "name": "ab",
                     "tags": [], "status": "unknown", "score": "high"});
    let problems = validate::errors(&schema, &bad);
    assert!(problems.iter().any(|p| p.contains("id")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("email")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("name")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("tags")), "{problems:?}");
    assert!(
        problems.iter().any(|p| p.contains("status")),
        "{problems:?}"
    );
    assert!(problems.iter().any(|p| p.contains("score")), "{problems:?}");
}
