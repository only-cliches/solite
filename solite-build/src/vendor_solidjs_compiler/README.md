# Vendored SolidJS compiler core

This directory contains the host-independent compiler core from the SolidJS
repository, package `packages/compiler`, pinned to commit
`5420b4a7cd739c4c9cc8a6fff59412cae29a2920` (tag `solid-js@2.0.4`). It is
vendored here so `solite-build` can be published to crates.io without a Git
dependency.

Solite embeds the universal renderer compiler API only. The upstream Node/N-API
adapter and optional TSRX frontend are not included. Internal `crate::` paths
were rebased under `crate::solidjs_compiler::` to embed the compiler core as a
private module. See `LICENSE-SOLIDJS-COMPILER` for the upstream MIT license.
