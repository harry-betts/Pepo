//! Vanilla worldgen JSON (density functions, noise routers) as an owned tree, shared by the build time code generator
//! (`tools/pumpkin-codegen`) and the server (data pack noise settings). No block or registry types here: names stay
//! strings and the user lowers the tree.

pub mod flat;
pub mod parse;
pub mod repr;
pub mod router;

/// Errors are one line naming what is wrong with the document.
pub type Result<T> = std::result::Result<T, String>;
