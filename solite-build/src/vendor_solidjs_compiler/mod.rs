//! Vendored Solid JSX compiler core from `solidjs/solid`.
#![allow(unexpected_cfgs)]
#![allow(dead_code, unused_imports)]

mod compiler;
mod dom;
mod error;
mod shared;
mod ssr;
mod universal;

pub use compiler::{CompileOptions, Generate, compile};
pub use error::{CompileError, CompileErrorKind};
