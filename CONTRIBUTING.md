# Contributing

Small, focused changes are welcome. This crate is one binary with no runtime dependencies beyond a
Rust toolchain.

## Before you open a pull request

Run what CI runs, from the repository root:

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
cargo build --release
./scripts/e2e.sh
```

`scripts/e2e.sh` starts the real server against the real Petstore document and drives it with `curl`,
validating every response against the spec's own schemas. A change that passes unit tests can still
fail there, which is the point of running it.

## Claims need evidence

Every claim in `README.md` or `docs/VERIFICATION.md` should name the command or test that produced it,
and the output belongs in `docs/evidence/`. Performance numbers need the machine, the fixture and the
method next to them. If something could not be verified, say so in `docs/VERIFICATION.md` instead of
leaving the claim implied.

## Adding a feature

- Routes and schemas come from the document. If a feature needs a hand-written route, it belongs
  behind a flag and in the README.
- A mock must never invent data to make a client pass. An unknown id is a 404; a schema that cannot
  be resolved is an error at load time.
- New behaviour needs a test that drives it over a real socket (`tests/server_http.rs`), not only a
  unit test.

## Security

This is a mock for a trusted machine: no auth, no TLS, no CORS. Do not report missing auth as a
vulnerability; do report anything that lets a request escape the store or panic the server.
