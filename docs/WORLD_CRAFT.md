# DayZ World Craft

Native Rust desktop fork of DZWorldEditor. Original functionality, docking layout, shortcuts and project formats remain the reference. GPL-3.0 and upstream attribution are retained.

## Bootstrap

- Graphite World Craft palette, with existing themes preserved; ArtCraft-inspired direction, not a verified pixel match.
- Product title and fork source link.
- In-place updates disabled unless explicitly enabled on Windows; no release artifacts are published by this change.
- Existing binary target and settings path retained for now to avoid breaking tooling and migration.

## Next gates

1. Compile and test unchanged editor functionality on Windows and Linux; inspect platform-specific process launching, storage paths, work drive and renderer.
2. Separate settings and layout persistence with explicit migration; preserve project compatibility.
3. Compare original interface and ArtCraft reference screenshots; update shared visual components only, not docking or commands.
4. Add dayzmake adapter for PBO/config/signing/navmesh with capability detection and explicit failures. Retain Binarize via Windows/Proton until a verified native WRP compiler exists.
5. Test DZE/WRP imports, exports, terrain editing, roads, forests, mission editor, keyboard shortcuts, build and navmesh against upstream. macOS remains exploratory.

No runtime parity or platform support is claimed until tested.
