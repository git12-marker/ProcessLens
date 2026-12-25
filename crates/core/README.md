# crates/core

## Overview
Pure Rust domain crate (`processlens-core`) housing platform-independent process models, identity/diff logic, relationship classification, the `SystemInspector` contract, and the Process Graph builder.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - `#![forbid(unsafe_code)]` domain model, snapshot diffing, CPU tracker, parent-link classifier, `SystemInspector`/`MockInspector`, and `build_roadmap`.
