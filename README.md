# mocksmith

Point it at an OpenAPI document and get a running mock API: real routes, generated data that fits
the schemas, state that remembers what you POSTed, and optional latency you can dial up.

```
$ mocksmith serve --spec petstore.json --listen 127.0.0.1:8080
listening on http://127.0.0.1:8080 with 19 routes

$ curl -s localhost:8080/pet/1
{"id":1,"name":"cedar-812","photoUrls":["delta-77"],"status":"available"}

$ curl -s -X POST localhost:8080/pet -H 'content-type: application/json' \
       -d '{"name":"rex","photoUrls":[]}'
{"id":4,"name":"rex","photoUrls":[]}

$ curl -s localhost:8080/pet/4
{"id":4,"name":"rex","photoUrls":[]}
```

## Why

Testing a client against a mock usually means writing fixtures by hand and then watching them drift
from the spec. mocksmith reads the spec you already have: the routes come from `paths`, the shapes
come from the schemas, and `id` is an integer when the schema says it is.

## Install

Download the archive for your platform from the
[latest release](https://github.com/kahl-desifn/mocksmith/releases/latest). Linux builds are static
musl binaries; Windows builds are `x86_64-pc-windows-msvc`. macOS builds are not published because
the macOS runners for this repository are cancelled in the queue. Build from source with
`cargo build --release` (Rust 1.89 or newer).

## Commands

| Command | What it does |
| --- | --- |
| `mocksmith serve --spec FILE` | Run the mock server. `--listen`, `--latency-ms`, `--jitter-ms`, `--seed`, `--items` |
| `mocksmith routes --spec FILE` | Print the routes the server would build, one per line |
| `mocksmith sample --spec FILE --path /pets --count 3` | Print generated objects without starting a server |
| `mocksmith validate --spec FILE --path /pets --body FILE` | Check a JSON body against the documented schema (`--body -` reads stdin) |

JSON and YAML specs both load. `--seed` makes generated data reproducible; `--items` decides how many
objects each collection starts with.

## What "stateful" means here

```mermaid
flowchart LR
    S[OpenAPI document] -->|paths, methods, schemas| R[router]
    S -->|item schema| G[generator]
    G -->|seed data| M[(in-memory store)]
    C[client] -->|GET /pets| R
    C -->|POST /pets| R
    R -->|list, get, create, replace, patch, delete| M
    M -->|JSON| C
```

- `GET /pets` lists, `GET /pets/{id}` returns one item or 404, `POST /pets` creates and assigns the
  next id, `PUT /pets/{id}` and `PUT /pets` (id in the body) replace, `PATCH /pets/{id}` merges,
  `DELETE /pets/{id}` removes and then 404s.
- Ids follow the schema: `id: integer` gives numbers, anything else gives strings.
- An unknown id is a 404. The server never invents an item to make a client happy.

## Generated data

Values come from the schema: `format: email` gives `user7.431@example.invalid`, `format: uuid` gives a
uuid, enums pick one of their own values, arrays respect `minItems`, `required` fields are always
present, and optional ones appear about three times in four. `allOf`, `oneOf`, `anyOf` and `$ref`
(including nested and self-referencing schemas) are followed.

The `validate` command uses the same schemas to check a body, which is how the end-to-end test proves
that what the server returns matches the spec it was built from.

## Chaos latency

`--latency-ms` adds a fixed delay to every response and `--jitter-ms` adds a uniform random delay on
top. Measured through `curl` against the real binary with `--latency-ms 200 --jitter-ms 100`, eight
requests: min 201 ms, median 260 ms, max 300 ms. The distribution is uniform by design; it is not a
long-tail model.

## Performance

Against the release binary with a keep-alive client, serving the Petstore spec:

| Request | Median |
| --- | --- |
| `GET` one item, 3 items in the collection | 0.04 ms |
| `GET` one item, 5000 items in the collection | 0.04 ms |
| `GET` the whole collection, 5000 items | 11.9 ms (a ~1.3 MB JSON body) |

Single-item latency does not depend on collection size. The method, the fixture and one optimisation
that was measured and dropped are in `docs/bench.txt`.

## Roadmap

- A reset endpoint and optional persistence, so a test run can start clean without a restart.
- Validate request bodies and query parameters against the spec, not only responses.
- `application/xml` and `multipart/form-data` bodies.
- Auth and CORS flags for mocks that have to sit in front of a real browser.
- A long-tail latency model (log-normal) instead of uniform jitter.

## Unverified

YAML documents load but no YAML spec from the wild was tried here; Windows and macOS binaries are
built but only smoke-tested with `--version`; specs with callbacks, links or non-JSON bodies build
fewer routes than they document. The full list is in `docs/VERIFICATION.md`.

## Limits

- In memory only: restarting the server resets the data, and there is no persistence or reset
  endpoint yet.
- No authentication, no CORS, no TLS: this is a mock for a trusted test machine.
- No response examples from the spec are served: data is generated from schemas, not from `example`
  bodies (a top-level `example` on a schema is used when present).
- The validator checks types, `required`, `enum`, `items`, `properties`, `minLength`/`maxLength`,
  `minItems` and a handful of formats. It is not a full JSON Schema engine and does not claim to be.
- Query parameters and request bodies are not validated against the spec, only responses are.

## Development

```
cargo test --all
cargo clippy --all-targets --all-features -- -D warnings
./scripts/e2e.sh          # real server, real Petstore spec, curl, schema-checked responses
```

`docs/VERIFICATION.md` lists what has actually been run and what has not. MIT licensed.
