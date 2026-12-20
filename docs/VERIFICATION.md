# Verification log

Every claim here comes from a command run in this environment. Raw output is in `docs/evidence/`.

## What was verified

| Claim | How | Evidence |
| --- | --- | --- |
| A real public OpenAPI document loads | `docs/fixtures/petstore.json`, fetched from `petstore3.swagger.io`, 19 operations | `docs/evidence/e2e.txt` check 01 |
| Routes come from `paths` | `mocksmith routes` on the real spec | `docs/evidence/e2e.txt` check 01 |
| The server starts and answers over HTTP | real binary, `curl` against `127.0.0.1` | `docs/evidence/e2e.txt` check 02 |
| Served items match the spec's schema | response piped into `mocksmith validate --path /pet/{petId}` | `docs/evidence/e2e.txt` checks 03, 06 |
| A POST is remembered by a later GET | create, then fetch by the returned id, name compared | `docs/evidence/e2e.txt` check 05 |
| PUT replaces and DELETE removes | PUT then GET, DELETE then GET expects 404 | `docs/evidence/e2e.txt` checks 07-08 |
| An unknown id is a 404, not an invented item | GET `/pet/999999` | `docs/evidence/e2e.txt` check 09 |
| Chaos latency is applied and spread | 8 requests with `--latency-ms 200 --jitter-ms 100`, timings recorded | `docs/evidence/e2e.txt` checks 10-11 (min 201 ms, median 260 ms, max 300 ms) |
| Generated data is reproducible per seed | two `sample` runs with the same seed compared, a third with another seed | `docs/evidence/e2e.txt` checks 12-13 |
| Generated data matches its schema | 1000 generated objects validated in a test; the e2e validates sampled data | `tests/generation.rs`, `docs/evidence/e2e.txt` check 14 |
| Refs, including cyclic ones, resolve | inline document with a self-referencing schema | `tests/spec.rs` |
| The store keeps ids and state correctly | create/get/replace/delete, integer vs string ids | `tests/state.rs` |
| A missing spec fails cleanly | exit code 2 | `docs/evidence/e2e.txt` check 15 |

## Not verified

- **Specs other than Petstore.** One real public document was used. Documents with unusual shapes
  (callbacks, links, `multipart/form-data`, `application/xml`) are not covered and may build fewer
  routes than expected.
- **YAML specs against a real file.** The loader handles YAML, and the JSON path is exercised end to
  end; no YAML document from the wild was loaded here.
- **Windows and macOS.** No machine to run them on.

## Research Protocol notes

- **The seed data was wrong at first, and the schema check caught it.** The server seeded collections
  from the first array property it found in the response schema, so a `Pet` came out as a string and
  ids were strings where the spec says integer. Both were found by validating real responses against
  the real schema, not by reading the code; the fix is in `item_schema_of` and `id_style_of`.
- **`PUT /pet` with the id in the body exists in the wild.** Petstore uses it, so the router handles
  both that and `PUT /pet/{id}`.
- **A closed pipe is not an error.** `mocksmith routes | head` used to panic on `EPIPE`; output now
  ignores a closed pipe.

## Known limits at 0.1.0

- In-memory state only; no persistence, no reset endpoint.
- No auth, CORS or TLS.
- Responses are validated against schemas by the test suite, not by the server at runtime.
- Query parameters and request bodies are not validated.
