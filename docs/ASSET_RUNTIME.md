# Integrated asset runtime

Selected runtime discovery ideas adapted from DayZ Asset Workbench (MIT, copyright 2026 JustWats; notice in third-party). No external Workbench installation is required. No private project data or assets are copied.

Linux: set DAYZ_WINE_PATH to a Wine/Proton wine executable if automatic discovery is insufficient, and DAYZ_WINE_PREFIX to an initialized dedicated Wine prefix. This first adapter invokes DayZDiag via Wine, but does not yet translate game path arguments or create private drive mappings; live launches are unverified. Windows behavior is preserved. Binarize staging and ODOL validation are future work. No new 8WVR compiler is in scope.
