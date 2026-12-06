# Integrated asset runtime

Selected runtime discovery ideas adapted from DayZ Asset Workbench (MIT, copyright 2026 JustWats; notice in third-party). No external Workbench installation is required. No private project data or assets are copied.

## Linked mod assets

A map can link mod folders and individual PBO files, so objects whose models live inside a mod show up in the editor without unpacking anything by hand. Open **Project > General > Linked mods** and use **Mod folder**, **Add PBO** or **Reload**. The list is stored in the project as `asset_sources`, so it comes back when the map is opened again.

A mod folder may be the `@Mod` folder itself or its `Addons` folder; every `.pbo` in it is linked. A single `.pbo` can be added on its own. Relative entries are read from the project folder, so a mod shipped beside the map keeps working after the project is moved.

PBOs are read with the DayZ Tools `BankRev.exe` of the configured DayZ Tools folder. The prefix and every entry path are checked before anything is written: no `..`, no drive letters, no absolute paths, no Windows device names (`CON`, `PRN`, `AUX`, `NUL`, `COM0`-`COM9`, `LPT0`-`LPT9`), no trailing dots or spaces, so an archive cannot write outside the cache. An ordinary folder such as `comp` or `com` is not a device. A PBO is unpacked once into `linked-pbos/<hash of path, size and modified time>` in the editor data folder, and the folder is renamed into place only after the extraction succeeded, so an interrupted read never leaves a half-unpacked archive behind.

Linked roots are searched after the work drive. A vanilla model is therefore always read from `P:\`, and a mod cannot silently replace it; a linked root only answers for models the work drive does not have. Models, `.paa` textures and `.rvmat` materials are all resolved through the linked roots, and thumbnails of objects from a linked mod are cached in their own folder so they do not mix with work drive thumbnails.

A missing DayZ Tools folder, a malformed archive or a source that no longer exists is reported as a warning and does not stop the project from opening. Use **Check map** to see which models and textures are still missing.

## Vanilla assets on the work drive

The editor and the build read vanilla models, textures and materials straight from the work drive
(`P:\dz`, `P:\Core`, `P:\graphics`, `P:\gui` and the other prefixes). Unpack the DayZ `addons\*.pbo`
with their prefixes so the tree sits at `P:\<prefix>\`; nothing else is needed.

A full install keeps those models binarised (`ODOL`), which the editor reads for display and the
build takes as they are. Only the real-asset tests want the source `MLOD`; they skip a model they
cannot read.

`P:` is often a `subst` drive (`subst P: D:\DayZ`). It does not survive a reboot or a crashed
session, and the editor then reports every vanilla model as missing until it is mounted again.

Linux: set DAYZ_WINE_PATH to a Wine/Proton wine executable if automatic discovery is insufficient, and DAYZ_WINE_PREFIX to an initialized dedicated Wine prefix. This first adapter invokes DayZDiag via Wine, but does not yet translate game path arguments or create private drive mappings; live launches are unverified. Windows behavior is preserved. Binarize staging and ODOL validation are future work. No new 8WVR compiler is in scope.

## Local terrain compiler

The existing AddonBuilder pipeline uses the user's installed DayZ Tools Binarize. No official executables are bundled. On Windows select the DayZ Tools installation and work drive as before. On Linux select those same host folders, set `DAYZ_WINE_PREFIX` to an initialized dedicated Wine prefix and optionally `DAYZ_WINE_PATH` to an executable Wine binary. The prefix's `dosdevices/p:` must already point to the selected work drive. The DayZ Tools directory must be accessible via an existing mapped Wine drive, for example T: or Z:. All AddonBuilder path arguments are translated using these mappings; the editor does not modify them. The prefix must provide any runtimes required by AddonBuilder. Actual Wine terrain compilation still requires an end-to-end test with installed DayZ Tools. DayZDiag is not needed to build a map.
