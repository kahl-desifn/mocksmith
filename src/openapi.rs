//! The part of `OpenAPI` this tool reads: paths, operations and schemas.
//!
//! Only what a mock server needs is modelled. Anything else in the document is
//! ignored rather than rejected, so a real spec from the wild loads.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::Value;

/// One documented operation.
#[derive(Debug, Clone)]
pub struct Operation {
    /// Path template, as written in the spec, e.g. `/pets/{petId}`.
    pub path: String,
    /// Upper-case method.
    pub method: String,
    /// Schema of the request body, when the operation takes one.
    pub request: Option<Value>,
    /// Schema of a successful response body.
    pub response: Option<Value>,
    /// Name of the path parameter, when the path has exactly one.
    pub path_parameter: Option<String>,
}

/// A parsed document.
#[derive(Debug, Clone, Default)]
pub struct Document {
    /// Operations, in the order the paths appear.
    pub operations: Vec<Operation>,
}

impl Document {
    /// Load a spec from a JSON or YAML file.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read, parsed, or has no paths.
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let value: Value = if path.extension().is_some_and(|ext| ext == "json") {
            serde_json::from_str(&text)
                .with_context(|| format!("parsing {} as JSON", path.display()))?
        } else {
            let yaml: serde_yaml::Value = serde_yaml::from_str(&text)
                .with_context(|| format!("parsing {} as YAML", path.display()))?;
            serde_json::to_value(yaml).context("converting YAML to JSON")?
        };
        Self::from_value(&value)
    }

    /// Build a document from an already parsed value.
    ///
    /// # Errors
    ///
    /// Returns an error when the document has no `paths` object.
    pub fn from_value(value: &Value) -> Result<Self> {
        let paths = value
            .get("paths")
            .and_then(Value::as_object)
            .context("the document has no paths object")?;
        if paths.is_empty() {
            bail!("the document lists no paths");
        }
        let components = value.get("components").cloned().unwrap_or(Value::Null);
        // A $ref that points nowhere would otherwise resolve to an empty schema
        // and the generator would invent a string for it. Say so instead.
        let mut missing = Vec::new();
        collect_missing_refs(value, &components, 0, &mut missing);
        if !missing.is_empty() {
            missing.sort();
            missing.dedup();
            bail!(
                "the document references schemas that do not exist: {}",
                missing.join(", ")
            );
        }
        let mut operations = Vec::new();
        for (path, item) in paths {
            let Some(item) = item.as_object() else {
                continue;
            };
            for method in ["get", "post", "put", "patch", "delete"] {
                let Some(operation) = item.get(method) else {
                    continue;
                };
                let parameters: Vec<&str> = path_parameters(path);
                operations.push(Operation {
                    path: path.clone(),
                    method: method.to_ascii_uppercase(),
                    request: operation
                        .pointer("/requestBody/content/application~1json/schema")
                        .map(|schema| resolve(schema, &components, 0)),
                    response: successful_response_schema(operation)
                        .map(|schema| resolve(&schema, &components, 0)),
                    path_parameter: (parameters.len() == 1).then(|| parameters[0].to_string()),
                });
            }
        }
        if operations.is_empty() {
            bail!("the document lists no operations");
        }
        Ok(Self { operations })
    }

    /// The operations for one path.
    #[must_use]
    pub fn for_path(&self, path: &str) -> Vec<&Operation> {
        self.operations
            .iter()
            .filter(|operation| operation.path == path)
            .collect()
    }

    /// Distinct collection roots, e.g. `/pets` for `/pets/{petId}`.
    #[must_use]
    pub fn collections(&self) -> Vec<String> {
        let mut names: BTreeSet<String> = BTreeSet::new();
        for operation in &self.operations {
            let mut segments = operation.path.split('/').filter(|part| !part.is_empty());
            if let Some(first) = segments.next() {
                if !first.starts_with('{') {
                    names.insert(first.to_string());
                }
            }
        }
        names.into_iter().collect()
    }
}

/// Collect `$ref` targets that `components` does not define.
fn collect_missing_refs(
    value: &Value,
    components: &Value,
    depth: usize,
    missing: &mut Vec<String>,
) {
    if depth > 32 {
        return;
    }
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                let name = reference.rsplit('/').next().unwrap_or_default();
                if components.pointer(&format!("/schemas/{name}")).is_none() {
                    missing.push(reference.to_string());
                }
            }
            for inner in object.values() {
                collect_missing_refs(inner, components, depth + 1, missing);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_missing_refs(item, components, depth + 1, missing);
            }
        }
        _ => {}
    }
}

fn successful_response_schema(operation: &Value) -> Option<Value> {
    let responses = operation.get("responses")?.as_object()?;
    let mut keys: Vec<&String> = responses.keys().collect();
    keys.sort();
    for key in keys {
        if key.starts_with('2') {
            let response = &responses[key];
            if let Some(schema) = response.pointer("/content/application~1json/schema") {
                return Some(schema.clone());
            }
        }
    }
    None
}

fn path_parameters(path: &str) -> Vec<&str> {
    path.split('/')
        .filter(|segment| segment.starts_with('{') && segment.ends_with('}'))
        .map(|segment| &segment[1..segment.len() - 1])
        .collect()
}

/// Follow `$ref` into `components`, up to a depth limit so a cyclic document
/// cannot hang the loader.
fn resolve(schema: &Value, components: &Value, depth: usize) -> Value {
    if depth > 16 {
        return Value::Null;
    }
    let Some(reference) = schema.get("$ref").and_then(Value::as_str) else {
        // Resolve nested schemas too: properties and array items may point at
        // components as well.
        let mut resolved = schema.clone();
        if let Some(object) = resolved.as_object_mut() {
            for key in ["items", "additionalProperties"] {
                if let Some(inner) = object.get(key).cloned() {
                    object.insert(key.to_string(), resolve(&inner, components, depth + 1));
                }
            }
            if let Some(properties) = object.get_mut("properties").and_then(Value::as_object_mut) {
                let keys: Vec<String> = properties.keys().cloned().collect();
                for key in keys {
                    let inner = properties[&key].clone();
                    properties.insert(key, resolve(&inner, components, depth + 1));
                }
            }
            for key in ["allOf", "anyOf", "oneOf"] {
                if let Some(list) = object.get(key).and_then(Value::as_array).cloned() {
                    let resolved: Vec<Value> = list
                        .iter()
                        .map(|item| resolve(item, components, depth + 1))
                        .collect();
                    object.insert(key.to_string(), Value::Array(resolved));
                }
            }
        }
        return resolved;
    };
    let name = reference.rsplit('/').next().unwrap_or_default();
    components
        .pointer(&format!("/schemas/{name}"))
        .map_or(Value::Null, |found| resolve(found, components, depth + 1))
}
