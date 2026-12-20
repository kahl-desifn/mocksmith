//! Loading a document: refs, path parameters, collections.

use mocksmith::openapi::Document;
use serde_json::json;

fn document() -> Document {
    Document::from_value(&json!({
        "openapi": "3.0.0",
        "paths": {
            "/pets": {
                "get": {"responses": {"200": {"content": {"application/json": {"schema":
                    {"type": "array", "items": {"$ref": "#/components/schemas/Pet"}}}}}}},
                "post": {"requestBody": {"content": {"application/json": {"schema":
                    {"$ref": "#/components/schemas/Pet"}}}},
                    "responses": {"201": {"content": {"application/json": {"schema":
                        {"$ref": "#/components/schemas/Pet"}}}}}}
            },
            "/pets/{petId}": {
                "get": {"responses": {"200": {"content": {"application/json": {"schema":
                    {"$ref": "#/components/schemas/Pet"}}}}}},
                "delete": {"responses": {"204": {}}}
            }
        },
        "components": {"schemas": {"Pet": {
            "type": "object",
            "required": ["name"],
            "properties": {
                "id": {"type": "integer"},
                "name": {"type": "string"},
                "tag": {"$ref": "#/components/schemas/Tag"}
            }
        }, "Tag": {"type": "object", "properties": {"label": {"type": "string"}}}}}
    }))
    .expect("document")
}

#[test]
fn operations_are_read_with_their_methods_and_parameters() {
    let document = document();
    let pets = document.for_path("/pets");
    assert_eq!(pets.len(), 2);
    assert!(pets
        .iter()
        .all(|operation| operation.path_parameter.is_none()));
    let one = document.for_path("/pets/{petId}");
    assert!(one.iter().any(|operation| operation.method == "DELETE"));
    assert_eq!(one[0].path_parameter.as_deref(), Some("petId"));
}

#[test]
fn refs_are_resolved_including_nested_ones() {
    let document = document();
    let operation = document
        .for_path("/pets/{petId}")
        .into_iter()
        .find(|operation| operation.method == "GET")
        .expect("get");
    let schema = operation.response.as_ref().expect("schema");
    assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("object"));
    assert_eq!(
        schema
            .pointer("/properties/tag/properties/label/type")
            .and_then(|v| v.as_str()),
        Some("string"),
        "a nested $ref is resolved too"
    );
}

#[test]
fn collections_are_the_first_path_segment() {
    let document = document();
    assert_eq!(document.collections(), vec!["pets".to_string()]);
}

#[test]
fn a_document_without_paths_is_an_error() {
    assert!(Document::from_value(&json!({"openapi": "3.0.0"})).is_err());
    assert!(Document::from_value(&json!({"paths": {}})).is_err());
}

#[test]
fn a_cyclic_ref_does_not_hang() {
    let document = Document::from_value(&json!({
        "paths": {"/nodes": {"get": {"responses": {"200": {"content": {"application/json": {"schema":
            {"$ref": "#/components/schemas/Node"}}}}}}}},
        "components": {"schemas": {"Node": {"type": "object", "properties": {
            "child": {"$ref": "#/components/schemas/Node"}}}}}
    }));
    assert!(
        document.is_ok(),
        "a self-referencing schema must still load"
    );
}
