//! mocksmith: turn an `OpenAPI` document into a stateful mock REST server.

#![deny(missing_docs)]
#![warn(clippy::pedantic)]

pub mod fake;
pub mod openapi;
pub mod server;
pub mod store;
pub mod validate;
