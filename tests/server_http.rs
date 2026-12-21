//! The server, driven over a real socket. These tests start the built binary,
//! so they cover routing, state and the HTTP layer together.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mocksmith")
}

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(spec: &std::path::Path, seed: u64) -> Server {
    // Pick a free port by binding and releasing one; the window is small and a
    // retry loop below covers a collision.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("addr").port()
    };
    let child = Command::new(binary())
        .arg("serve")
        .arg("--spec")
        .arg(spec)
        .arg("--listen")
        .arg(format!("127.0.0.1:{port}"))
        .arg("--seed")
        .arg(seed.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let server = Server { child, port };
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", server.port)).is_ok() {
            return server;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the server did not start on port {port}");
}

/// A tiny HTTP/1.1 client: enough for one request, no dependencies.
fn request(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let body = body.unwrap_or("");
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).expect("write head");
    stream.write_all(body.as_bytes()).expect("write body");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

fn write_spec(dir: &std::path::Path, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, contents).expect("write spec");
    path
}

const PETS: &str = r##"{
  "openapi": "3.0.0",
  "paths": {
    "/pets": {
      "get": {"responses": {"200": {"content": {"application/json": {"schema":
        {"type": "array", "items": {"$ref": "#/components/schemas/Pet"}}}}}}},
      "post": {"responses": {"201": {"content": {"application/json": {"schema":
        {"$ref": "#/components/schemas/Pet"}}}}}}
    },
    "/pets/{petId}": {
      "get": {"responses": {"200": {"content": {"application/json": {"schema":
        {"$ref": "#/components/schemas/Pet"}}}}}},
      "delete": {"responses": {"204": {}}}
    }
  },
  "components": {"schemas": {"Pet": {"type": "object", "required": ["name"],
    "properties": {"id": {"type": "integer"}, "name": {"type": "string"}}}}}
}"##;

#[test]
fn a_post_is_visible_to_a_later_get() {
    let dir = tempfile::tempdir().expect("dir");
    let spec = write_spec(dir.path(), "pets.json", PETS);
    let server = start(&spec, 3);

    let (status, body) = request(server.port, "POST", "/pets", Some(r#"{"name":"rex"}"#));
    assert_eq!(status, 201, "body: {body}");
    let id = serde_json::from_str::<serde_json::Value>(&body)
        .expect("json")
        .get("id")
        .cloned()
        .expect("id");
    assert!(id.is_number(), "the schema says integer, got {id}");

    let (status, body) = request(server.port, "GET", &format!("/pets/{id}"), None);
    assert_eq!(status, 200);
    assert!(body.contains("rex"), "body: {body}");
}

#[test]
fn an_unknown_id_is_a_404() {
    let dir = tempfile::tempdir().expect("dir");
    let spec = write_spec(dir.path(), "pets.json", PETS);
    let server = start(&spec, 3);
    let (status, _) = request(server.port, "GET", "/pets/999999", None);
    assert_eq!(status, 404);
}

#[test]
fn concurrent_posts_get_distinct_ids() {
    let dir = tempfile::tempdir().expect("dir");
    let spec = write_spec(dir.path(), "pets.json", PETS);
    let server = start(&spec, 3);
    let port = server.port;

    let handles: Vec<_> = (0..12)
        .map(|index| {
            std::thread::spawn(move || {
                let (status, body) = request(
                    port,
                    "POST",
                    "/pets",
                    Some(&format!(r#"{{"name":"pet-{index}"}}"#)),
                );
                assert_eq!(status, 201);
                let value: serde_json::Value = serde_json::from_str(&body).expect("json");
                value.get("id").cloned().expect("id")
            })
        })
        .collect();

    let mut ids: Vec<String> = handles
        .into_iter()
        .map(|handle| handle.join().expect("thread").to_string())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 12, "ids must be unique: {ids:?}");
}

#[test]
fn two_paths_that_differ_only_in_the_parameter_name_are_one_route() {
    let dir = tempfile::tempdir().expect("dir");
    let spec = write_spec(
        dir.path(),
        "conflict.json",
        r##"{
          "openapi": "3.0.0",
          "paths": {
            "/pets/{petId}": {"get": {"responses": {"200": {"content": {"application/json": {"schema":
              {"type": "object", "properties": {"id": {"type": "integer"}}}}}}}}},
            "/pets/{id}": {"delete": {"responses": {"204": {}}}}
          }
        }"##,
    );
    let server = start(&spec, 1);
    let (status, _) = request(server.port, "GET", "/pets/1", None);
    assert_eq!(status, 200, "the first spelling serves GET");
    let (status, _) = request(server.port, "DELETE", "/pets/1", None);
    assert_eq!(status, 204, "the second spelling's method is folded in");
}

#[test]
fn a_spec_with_a_dangling_ref_exits_2_with_a_message() {
    let dir = tempfile::tempdir().expect("dir");
    let spec = write_spec(
        dir.path(),
        "dangling.json",
        r##"{"openapi":"3.0.0","paths":{"/things":{"get":{"responses":{"200":{"content":
           {"application/json":{"schema":{"$ref":"#/components/schemas/Nope"}}}}}}}}}"##,
    );
    let output = Command::new(binary())
        .arg("sample")
        .arg("--spec")
        .arg(&spec)
        .arg("--path")
        .arg("/things")
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Nope"), "stderr: {stderr}");
}
