//! Generating a value that fits a schema.
//!
//! The generator is deterministic: the same seed and the same schema give the
//! same object, which is what makes a mock server reproducible in a test.

use serde_json::{json, Map, Value};

/// A tiny xorshift generator, so no random dependency is needed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seed the generator. Zero is replaced, because xorshift cannot start there.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `bound`.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            0
        } else {
            self.next() % bound
        }
    }

    /// True with the given probability.
    pub fn chance(&mut self, numerator: u64, denominator: u64) -> bool {
        self.below(denominator.max(1)) < numerator
    }
}

/// Build a value for `schema`.
#[must_use]
pub fn value(schema: &Value, rng: &mut Rng) -> Value {
    if let Some(example) = schema.get("example") {
        return example.clone();
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array) {
        if !allowed.is_empty() {
            let index = usize::try_from(rng.below(allowed.len() as u64)).unwrap_or(0);
            return allowed[index].clone();
        }
    }
    // allOf: merge the parts, which is what most real specs mean by it.
    if let Some(parts) = schema.get("allOf").and_then(Value::as_array) {
        let mut merged = Map::new();
        for part in parts {
            if let Value::Object(object) = value(part, rng) {
                for (key, inner) in object {
                    merged.insert(key, inner);
                }
            }
        }
        return Value::Object(merged);
    }
    if let Some(options) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
    {
        if !options.is_empty() {
            let index = usize::try_from(rng.below(options.len() as u64)).unwrap_or(0);
            return value(&options[index], rng);
        }
    }

    let kind = schema
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| infer_type(schema));

    match kind {
        "object" => object(schema, rng),
        "array" => {
            let count = schema
                .get("minItems")
                .and_then(Value::as_u64)
                .unwrap_or(1 + rng.below(3));
            let item = schema
                .get("items")
                .cloned()
                .unwrap_or(json!({"type": "string"}));
            Value::Array((0..count).map(|_| value(&item, rng)).collect())
        }
        "integer" => {
            let min = schema.get("minimum").and_then(Value::as_i64).unwrap_or(1);
            let max = schema
                .get("maximum")
                .and_then(Value::as_i64)
                .unwrap_or(min + 1000);
            let span = u64::try_from((max - min).max(1)).unwrap_or(1);
            json!(min + i64::try_from(rng.below(span)).unwrap_or(0))
        }
        "number" => {
            let min = schema.get("minimum").and_then(Value::as_f64).unwrap_or(0.0);
            let max = schema
                .get("maximum")
                .and_then(Value::as_f64)
                .unwrap_or(min + 1000.0);
            let fraction = f64::from(u32::try_from(rng.below(10_000)).unwrap_or(0)) / 10_000.0;
            json!(((max - min) * fraction + min * 1.0 * 1.0).max(min))
        }
        "boolean" => json!(rng.chance(1, 2)),
        "null" => Value::Null,
        _ => string_for(schema, rng),
    }
}

fn infer_type(schema: &Value) -> &'static str {
    if schema.get("properties").is_some() {
        "object"
    } else if schema.get("items").is_some() {
        "array"
    } else {
        "string"
    }
}

fn object(schema: &Value, rng: &mut Rng) -> Value {
    let mut out = Map::new();
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for (name, property) in properties {
            // Optional properties appear most of the time, so a mock looks real
            // without every field always being present.
            let keep = required.contains(&name.as_str()) || rng.chance(3, 4);
            if keep {
                out.insert(name.clone(), value(property, rng));
            }
        }
    }
    Value::Object(out)
}

fn string_for(schema: &Value, rng: &mut Rng) -> Value {
    let format = schema
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let number = rng.below(1000);
    match format {
        "email" => json!(format!("user{number}@example.invalid")),
        "uuid" => json!(format!("00000000-0000-4000-8000-{number:012}")),
        "date" => json!("2026-01-01"),
        "date-time" => json!("2026-01-01T00:00:00Z"),
        "uri" | "url" => json!(format!("https://example.invalid/{number}")),
        "hostname" => json!("example.invalid"),
        "ipv4" => json!("192.0.2.1"),
        _ => {
            let words = ["alpha", "bravo", "cedar", "delta", "ember"];
            let word = words[usize::try_from(rng.below(words.len() as u64)).unwrap_or(0)];
            let text = format!("{word}-{number}");
            // Only cut the text when the schema actually states a length, so an
            // unconstrained string is a readable word instead of one letter.
            let min = schema.get("minLength").and_then(Value::as_u64);
            let max = schema.get("maxLength").and_then(Value::as_u64);
            let limit = max.or(min).unwrap_or(24);
            json!(text
                .chars()
                .take(usize::try_from(limit).unwrap_or(24))
                .collect::<String>())
        }
    }
}
