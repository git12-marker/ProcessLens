# crates/windows

## Overview
Native Windows integration crate (`processlens-windows`) providing read-only process sampling, caching, Win32/NT API enrichment, and offline embedded Authenticode verification.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - `WindowsInspector` implementation of `SystemInspector`, `BaselineSampler`, `BoundedLru`, handle-rights guard, and collectors for cmdline, modules, network, services, signature/metadata, and tokens.
