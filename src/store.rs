//! The state behind the mock: one list per collection, with ids.
//!
//! State is what makes a mock useful: a POST followed by a GET has to return
//! what was posted, or the client under test is being lied to.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// How a collection numbers its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdStyle {
    /// Ids are strings, which is what most specs use.
    Text,
    /// Ids are integers, so a schema saying `id: integer` is honoured.
    Integer,
}

/// Everything the server remembers.
#[derive(Debug, Default)]
pub struct Store {
    collections: BTreeMap<String, Vec<Value>>,
    next_id: u64,
}

fn id_matches(stored: Option<&Value>, wanted: &str) -> bool {
    match stored {
        Some(Value::String(text)) => text == wanted,
        Some(Value::Number(number)) => number.to_string() == wanted,
        _ => false,
    }
}

impl Store {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every item in a collection.
    #[must_use]
    pub fn list(&self, collection: &str) -> Vec<Value> {
        self.collections
            .get(collection)
            .cloned()
            .unwrap_or_default()
    }

    /// How many items a collection holds.
    #[must_use]
    pub fn len(&self, collection: &str) -> usize {
        self.collections
            .get(collection)
            .map_or(0, std::vec::Vec::len)
    }

    /// One item by id, whether ids are strings or numbers.
    #[must_use]
    pub fn get(&self, collection: &str, id: &str) -> Option<Value> {
        self.collections
            .get(collection)?
            .iter()
            .find(|item| id_matches(item.get("id"), id))
            .cloned()
    }

    /// Add an item, assigning it an id in the collection's own style.
    pub fn create(&mut self, collection: &str, mut body: Value, style: IdStyle) -> Value {
        self.next_id += 1;
        let id = match style {
            IdStyle::Text => Value::String(self.next_id.to_string()),
            IdStyle::Integer => Value::from(self.next_id),
        };
        if let Value::Object(object) = &mut body {
            object.insert("id".to_string(), id);
        } else {
            let mut object = Map::new();
            object.insert("id".to_string(), id);
            object.insert("value".to_string(), body);
            body = Value::Object(object);
        }
        self.collections
            .entry(collection.to_string())
            .or_default()
            .push(body.clone());
        body
    }

    /// Replace an item, keeping its id.
    pub fn replace(&mut self, collection: &str, id: &str, mut body: Value) -> Option<Value> {
        let items = self.collections.get_mut(collection)?;
        let slot = items
            .iter_mut()
            .find(|item| id_matches(item.get("id"), id))?;
        let kept = slot
            .get("id")
            .cloned()
            .unwrap_or_else(|| Value::String(id.to_string()));
        if let Value::Object(object) = &mut body {
            object.insert("id".to_string(), kept);
        }
        *slot = body.clone();
        Some(body)
    }

    /// Remove an item.
    pub fn delete(&mut self, collection: &str, id: &str) -> bool {
        let Some(items) = self.collections.get_mut(collection) else {
            return false;
        };
        let before = items.len();
        items.retain(|item| !id_matches(item.get("id"), id));
        items.len() != before
    }
}
