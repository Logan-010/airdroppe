//! File sharing for native applications and WebAssembly browsers.
//!
//! Native builds use the default `native` feature (filesystem storage and mDNS).
//! Browser builds must disable default features and enable `wasm`; storage is
//! in-memory, and local address binding and mDNS discovery are unavailable.

#[cfg(all(feature = "native", feature = "wasm"))]
compile_error!("enable either the `native` or `wasm` feature, not both");
#[cfg(not(any(feature = "native", feature = "wasm")))]
compile_error!("enable either the `native` or `wasm` feature");

mod discovery;

mod fileshare;
pub use fileshare::{Share, ShareType};

mod node;
pub use node::{Node, NodeConfig};

pub mod code;
