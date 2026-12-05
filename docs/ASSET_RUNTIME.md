# Integrated asset runtime

Selected runtime discovery ideas adapted from DayZ Asset Workbench (MIT, copyright 2026 JustWats; notice in third-party). No external Workbench installation is required. No private project data or assets are copied.

Linux: set DAYZ_WINE_PATH to a Wine/Proton wine executable if automatic discovery is insufficient, and DAYZ_WINE_PREFIX to an initialized dedicated Wine prefix. This first adapter invokes DayZDiag via Wine, but does not yet translate game path arguments or create private drive mappings; live launches are unverified. Windows behavior is preserved. Binarize staging and ODOL validation are future work. No new 8WVR compiler is in scope.

## Local terrain compiler

The existing AddonBuilder pipeline uses the user's installed DayZ Tools Binarize. No official executables are bundled. On Windows select the DayZ Tools installation and work drive as before. On Linux select those same host folders, set `DAYZ_WINE_PREFIX` to an initialized dedicated Wine prefix and optionally `DAYZ_WINE_PATH` to an executable Wine binary. The prefix's `dosdevices/p:` must already point to the selected work drive. The DayZ Tools directory must be accessible via an existing mapped Wine drive, for example T: or Z:. All AddonBuilder path arguments are translated using these mappings; the editor does not modify them. The prefix must provide any runtimes required by AddonBuilder. Actual Wine terrain compilation still requires an end-to-end test with installed DayZ Tools. DayZDiag is not needed to build a map.
