//! Building the HTTP server from a document.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde_json::Value;

use crate::fake::{self, Rng};
use crate::openapi::Document;
use crate::store::{IdStyle, Store};

/// How the server should behave.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Fixed delay added to every response, in milliseconds.
    pub latency_ms: u64,
    /// Extra uniform delay on top, in milliseconds.
    pub jitter_ms: u64,
    /// Seed for generated data, so a run is reproducible.
    pub seed: u64,
    /// How many items to put in each collection at startup.
    pub items: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            latency_ms: 0,
            jitter_ms: 0,
            seed: 1,
            items: 3,
        }
    }
}

/// What a handler needs.
pub struct AppState {
    store: Mutex<Store>,
    options: Options,
    id_styles: std::collections::BTreeMap<String, IdStyle>,
}

/// Build a router for `document`.
pub fn router(document: &Document, options: Options) -> Router {
    let mut store = Store::new();
    let mut rng = Rng::new(options.seed);

    // Seed each collection from the schema of its list response, so GET works
    // before anything is posted.
    let mut id_styles = std::collections::BTreeMap::new();
    for collection in document.collections() {
        let item_schema = document
            .operations
            .iter()
            .find(|operation| {
                collection_of(&operation.path) == collection && operation.response.is_some()
            })
            .and_then(|operation| item_schema_of(operation.response.as_ref()?));
        let style = id_style_of(item_schema.as_ref());
        id_styles.insert(collection.clone(), style);
        for _ in 0..options.items {
            let body = match &item_schema {
                Some(schema) => fake::value(schema, &mut rng),
                None => serde_json::json!({}),
            };
            store.create(&collection, body, style);
        }
    }

    let state = Arc::new(AppState {
        store: Mutex::new(store),
        options,
        id_styles,
    });

    // `/pets/{petId}` and `/pets/{id}` are the same route to a router: the
    // parameter name is documentation, not part of the match. Registering both
    // would panic, so the first spelling wins and the others are folded into it.
    let mut canonical: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let mut router = Router::new();
    for operation in &document.operations {
        let key = route_key(&operation.path);
        let path = canonical
            .entry(key)
            .or_insert_with(|| operation.path.clone())
            .clone();
        if path != operation.path {
            eprintln!(
                "mocksmith: {} {} uses the same route as {}; serving it there",
                operation.method, operation.path, path
            );
        }
        let has_parameter = operation.path_parameter.is_some();
        router = match (operation.method.as_str(), has_parameter) {
            ("GET", false) => router.route(&path, get(list_items)),
            ("GET", true) => router.route(&path, get(get_item)),
            ("POST", false) => router.route(&path, post(create_item)),
            ("PUT", true) => router.route(&path, put(replace_item)),
            ("PUT", false) => router.route(&path, put(replace_by_body)),
            ("PATCH", true) => router.route(&path, axum::routing::patch(patch_item)),
            ("DELETE", true) => router.route(&path, delete(delete_item)),
            _ => router,
        };
    }
    router.with_state(state)
}

/// A path with every parameter name removed, so `/pets/{petId}` and
/// `/pets/{id}` compare equal.
fn route_key(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if segment.starts_with('{') && segment.ends_with('}') {
                "{}"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn collection_of(path: &str) -> String {
    path.split('/')
        .find(|segment| !segment.is_empty() && !segment.starts_with('{'))
        .unwrap_or("items")
        .to_string()
}

/// A collection whose item schema says `id` is an integer gets integer ids.
fn id_style_of(item_schema: Option<&Value>) -> IdStyle {
    let kind = item_schema
        .and_then(|schema| schema.pointer("/properties/id/type"))
        .and_then(Value::as_str);
    if kind == Some("integer") || kind == Some("number") {
        IdStyle::Integer
    } else {
        IdStyle::Text
    }
}

fn item_schema_of(response: &Value) -> Option<Value> {
    // A list response is usually {type: array, items: {...}} or an object with
    // a single array property; both are handled.
    if response.get("type").and_then(Value::as_str) == Some("array") {
        return response.get("items").cloned();
    }
    // A list wrapper is an object with exactly one property, and that property
    // is the array. Any other object is the item itself: unwrapping the first
    // array property of a real entity (a pet's photoUrls) would seed the
    // collection with the wrong shape.
    if let Some(properties) = response.get("properties").and_then(Value::as_object) {
        if properties.len() == 1 {
            if let Some(value) = properties.values().next() {
                if value.get("type").and_then(Value::as_str) == Some("array") {
                    return value.get("items").cloned();
                }
            }
        }
    }
    Some(response.clone())
}

async fn chaos(state: &AppState) {
    let extra = if state.options.jitter_ms > 0 {
        // Cheap pseudo-random jitter from the clock: the point is a spread, not
        // cryptographic quality.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| u64::from(duration.subsec_nanos()));
        nanos % (state.options.jitter_ms + 1)
    } else {
        0
    };
    let total = state.options.latency_ms + extra;
    if total > 0 {
        tokio::time::sleep(Duration::from_millis(total)).await;
    }
}

async fn list_items(
    State(state): State<Arc<AppState>>,
    request: axum::extract::OriginalUri,
) -> Json<Value> {
    chaos(&state).await;
    let collection = collection_of(request.path());
    let items = state.store.lock().expect("store").list(&collection);
    Json(Value::Array(items))
}

async fn get_item(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    request: axum::extract::OriginalUri,
) -> Result<Json<Value>, StatusCode> {
    chaos(&state).await;
    let collection = collection_of(request.path());
    state
        .store
        .lock()
        .expect("store")
        .get(&collection, &id)
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn create_item(
    State(state): State<Arc<AppState>>,
    request: axum::extract::OriginalUri,
    body: Option<Json<Value>>,
) -> (StatusCode, Json<Value>) {
    chaos(&state).await;
    let collection = collection_of(request.path());
    let body = body.map_or_else(|| serde_json::json!({}), |Json(value)| value);
    let style = state
        .id_styles
        .get(&collection)
        .copied()
        .unwrap_or(IdStyle::Text);
    let created = state
        .store
        .lock()
        .expect("store")
        .create(&collection, body, style);
    (StatusCode::CREATED, Json(created))
}

async fn replace_item(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    request: axum::extract::OriginalUri,
    body: Option<Json<Value>>,
) -> Result<Json<Value>, StatusCode> {
    chaos(&state).await;
    let collection = collection_of(request.path());
    let body = body.map_or_else(|| serde_json::json!({}), |Json(value)| value);
    state
        .store
        .lock()
        .expect("store")
        .replace(&collection, &id, body)
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

/// `PUT /pets` with the id in the body, which some specs use instead of
/// `PUT /pets/{id}`.
async fn replace_by_body(
    State(state): State<Arc<AppState>>,
    request: axum::extract::OriginalUri,
    body: Option<Json<Value>>,
) -> Result<Json<Value>, StatusCode> {
    chaos(&state).await;
    let collection = collection_of(request.path());
    let Some(Json(Value::Object(object))) = body else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let Some(id) = object.get("id").map(|value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    state
        .store
        .lock()
        .expect("store")
        .replace(&collection, &id, Value::Object(object))
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn patch_item(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    request: axum::extract::OriginalUri,
    body: Option<Json<Value>>,
) -> Result<Json<Value>, StatusCode> {
    chaos(&state).await;
    let collection = collection_of(request.path());
    let mut store = state.store.lock().expect("store");
    let Some(existing) = store.get(&collection, &id) else {
        return Err(StatusCode::NOT_FOUND);
    };
    let mut merged = existing;
    if let (Value::Object(target), Some(Json(Value::Object(patch)))) = (&mut merged, body) {
        for (key, value) in patch {
            target.insert(key, value);
        }
    }
    store
        .replace(&collection, &id, merged)
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn delete_item(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    request: axum::extract::OriginalUri,
) -> StatusCode {
    chaos(&state).await;
    let collection = collection_of(request.path());
    if state.store.lock().expect("store").delete(&collection, &id) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}
