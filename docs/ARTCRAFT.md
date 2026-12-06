# ArtCraft design integration

Source: [craft-libs ArtCraft theme](https://github.com/storytold/craft-libs/blob/d056a1a1f999d5b2e8c843268b41234f262a3ffc/crates/theme/themes/artcraft.json), Storytold contributors, MIT OR Apache-2.0 (workspace licensing). Adapted numeric tokens only; no upstream widget implementation or assets copied.

DZWorldEditor uses egui 0.31.1 and egui_dock 0.16. Craft UI uses egui 0.37 with patched egui/winit and Rust 1.95. Do not mix widget types or replace the renderer/docking tree in this phase.

The World Craft Light preset maps source surface, text, border, hover and selection tokens to the existing Palette. Some values are adapted for contrast and existing widget semantics. The dark World Craft preset uses a slate-blue palette designed for the map editor.

Linux: Windows registry FFI is now target-gated; the non-Windows fallback reports no registry accent and dark appearance. Native OS theme detection is not yet implemented.

Next: validate CI, screenshot comparison with CADCraft/TextureCraft, audit remaining OS-specific APIs, and only then evaluate an egui migration. No runtime or visual parity claim yet.

Shared widgets now use consistent panel and dialog surfaces, toolbar plates, keyboard-focused tabs, selected-row accent markers and palette-based foreground strokes. Existing docking geometry, shortcut handling and viewport rendering are unchanged. Screenshot and interaction checks remain necessary on both platforms.
