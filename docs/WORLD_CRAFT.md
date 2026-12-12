# DayZ World Craft

Native Rust desktop fork of DZWorldEditor, maintained by GallenteProt since 2026. Original functionality,
docking layout, shortcuts and project formats remain the reference. GPL-3.0 and upstream attribution are retained.

## Status (0.7.2)

- Windows is the supported platform; Linux packages build and run, but the Binarize flow through Wine is not verified end to end.
- Native egui/OpenGL, no Electron or WebView.
- Windows Setup and Linux AppImage are published for tagged releases; in-place updates are verified on Windows.
- The editor opens without an activation key.
- A real shipped map was copied, all of its DayZ Editor mapping was imported into the WRP, and the result was packed into
  `world.pbo` and `data.pbo` by the official Binarize and AddonBuilder. The map check reports 0 errors.
- Mod folders and single PBOs can be linked to a project, so the models of a mod need no manual unpacking.
- The workspace test suite passes on Windows.

## Design notes

- Graphite World Craft palette, with the existing themes preserved; ArtCraft-inspired direction, not a verified pixel match.
- Product title and fork source link.
- Existing binary target and settings path retained to avoid breaking tooling and migration.
- Binarize, AddonBuilder, BankRev and NavMeshGenerator come from the user's installed DayZ Tools; none are bundled.
- No native WRP compiler is planned; the official Binarize stays the compiler.

## Next

1. Verify objects of an imported map inside the running game, and generate its navmesh.
2. Run the full Binarize flow on Linux through Wine.
3. Import already binarised worlds (`OPRW` v28/v32); the editor writes them, but cannot open them.
4. Sign released mods when a `.biprivatekey` is provided.
5. Test DPI, Wayland and X11 on Linux, and compare the interface against the ArtCraft reference screenshots.
