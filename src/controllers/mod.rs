#![allow(
    clippy::missing_errors_doc,
    clippy::unused_async,
    reason = "axum handlers must be async and report errors as HTTP responses"
)]

pub mod arts;
pub mod backoffice;
pub mod mixes;
pub mod utils;
