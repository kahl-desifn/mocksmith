//! The store is what makes the mock stateful; these are its guarantees.

use mocksmith::store::{IdStyle, Store};
use serde_json::json;

#[test]
fn created_items_come_back_by_id() {
    let mut store = Store::new();
    let created = store.create("pets", json!({"name": "rex"}), IdStyle::Text);
    let id = created
        .get("id")
        .and_then(|value| value.as_str())
        .expect("id");
    let fetched = store.get("pets", id).expect("item");
    assert_eq!(fetched.get("name"), Some(&json!("rex")));
    assert_eq!(store.len("pets"), 1);
}

#[test]
fn integer_id_schemas_get_integer_ids() {
    let mut store = Store::new();
    let created = store.create("pets", json!({"name": "rex"}), IdStyle::Integer);
    assert!(created.get("id").is_some_and(serde_json::Value::is_number));
    assert!(
        store.get("pets", "1").is_some(),
        "lookup by the string form works"
    );
}

#[test]
fn replace_keeps_the_id_and_delete_removes_the_item() {
    let mut store = Store::new();
    let created = store.create("pets", json!({"name": "rex"}), IdStyle::Text);
    let id = created
        .get("id")
        .and_then(|value| value.as_str())
        .expect("id")
        .to_string();
    let replaced = store
        .replace("pets", &id, json!({"name": "buddy"}))
        .expect("replaced");
    assert_eq!(replaced.get("name"), Some(&json!("buddy")));
    assert_eq!(
        replaced.get("id").and_then(|value| value.as_str()),
        Some(id.as_str())
    );

    assert!(store.delete("pets", &id));
    assert!(store.get("pets", &id).is_none());
    assert!(
        !store.delete("pets", &id),
        "deleting twice reports nothing removed"
    );
}

#[test]
fn an_unknown_collection_is_empty_not_an_error() {
    let store = Store::new();
    assert!(store.list("nothing").is_empty());
    assert!(store.get("nothing", "1").is_none());
}
