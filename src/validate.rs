//! A small JSON Schema checker, enough to prove that generated data and served
//! responses actually match the spec they came from.
//!
//! It checks types, `required`, `enum`, `items`, `properties` and the formats
//! this crate generates. It is deliberately not a full JSON Schema engine, and
//! says so in the README.

use serde_json::Value;

/// Every way `value` fails `schema`. Empty means it matches.
#[must_use]
pub fn errors(schema: &Value, value: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    check(schema, value, "$", &mut problems);
    problems
}

fn check(schema: &Value, value: &Value, at: &str, problems: &mut Vec<String>) {
    if schema.is_null() {
        return;
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array) {
        if !allowed.contains(value) {
            problems.push(format!("{at}: {value} is not one of the allowed values"));
        }
    }
    if let Some(parts) = schema.get("allOf").and_then(Value::as_array) {
        for part in parts {
            check(part, value, at, problems);
        }
    }
    if let Some(options) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
    {
        if !options.is_empty()
            && !options
                .iter()
                .any(|option| errors(option, value).is_empty())
        {
            problems.push(format!("{at}: matches none of the alternatives"));
        }
    }

    let expected = schema.get("type").and_then(Value::as_str);
    match expected {
        Some("object") => check_object(schema, value, at, problems),
        Some("array") => check_array(schema, value, at, problems),
        Some("integer") => {
            if !value.is_i64() && !value.is_u64() {
                problems.push(format!("{at}: {value} is not an integer"));
            }
        }
        Some("number") => {
            if !value.is_number() {
                problems.push(format!("{at}: {value} is not a number"));
            }
        }
        Some("string") => check_string(schema, value, at, problems),
        Some("boolean") => {
            if !value.is_boolean() {
                problems.push(format!("{at}: {value} is not a boolean"));
            }
        }
        Some("null") => {
            if !value.is_null() {
                problems.push(format!("{at}: {value} is not null"));
            }
        }
        Some(other) => problems.push(format!("{at}: unknown type {other}")),
        None => {}
    }
}

fn check_object(schema: &Value, value: &Value, at: &str, problems: &mut Vec<String>) {
    let Some(object) = value.as_object() else {
        problems.push(format!("{at}: expected an object, found {value}"));
        return;
    };
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for name in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(name) {
                problems.push(format!("{at}: missing required property {name}"));
            }
        }
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (name, property) in properties {
            if let Some(inner) = object.get(name) {
                check(property, inner, &format!("{at}.{name}"), problems);
            }
        }
    }
}

fn check_array(schema: &Value, value: &Value, at: &str, problems: &mut Vec<String>) {
    let Some(items) = value.as_array() else {
        problems.push(format!("{at}: expected an array, found {value}"));
        return;
    };
    if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
        if (items.len() as u64) < min {
            problems.push(format!("{at}: {} items, fewer than {min}", items.len()));
        }
    }
    if let Some(item_schema) = schema.get("items") {
        for (index, item) in items.iter().enumerate() {
            check(item_schema, item, &format!("{at}[{index}]"), problems);
        }
    }
}

fn check_string(schema: &Value, value: &Value, at: &str, problems: &mut Vec<String>) {
    let Some(text) = value.as_str() else {
        problems.push(format!("{at}: expected a string, found {value}"));
        return;
    };
    if let Some(min) = schema.get("minLength").and_then(Value::as_u64) {
        if (text.chars().count() as u64) < min {
            problems.push(format!("{at}: {text:?} is shorter than {min}"));
        }
    }
    if let Some(max) = schema.get("maxLength").and_then(Value::as_u64) {
        if (text.chars().count() as u64) > max {
            problems.push(format!("{at}: {text:?} is longer than {max}"));
        }
    }
    match schema.get("format").and_then(Value::as_str) {
        Some("email") => {
            if !text.contains('@') {
                problems.push(format!("{at}: {text:?} is not an email"));
            }
        }
        Some("uuid") => {
            if text.len() != 36 || text.matches('-').count() != 4 {
                problems.push(format!("{at}: {text:?} is not a uuid"));
            }
        }
        Some("date-time") => {
            if !(text.len() >= 19 && text.contains('T')) {
                problems.push(format!("{at}: {text:?} is not a date-time"));
            }
        }
        Some("uri" | "url") => {
            let looks_like_url = text.starts_with("http://") || text.starts_with("https://");
            if !looks_like_url {
                problems.push(format!("{at}: {text:?} is not a url"));
            }
        }
        _ => {}
    }
}
