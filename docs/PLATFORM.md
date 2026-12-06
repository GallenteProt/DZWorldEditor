# Native platform groundwork

World Craft stores its own settings and cache separately from upstream: Windows `%LOCALAPPDATA%/DayZWorldCraft`, Linux `$XDG_DATA_HOME/dayz-world-craft` or `~/.local/share/dayz-world-craft`, macOS `~/Library/Application Support/DayZWorldCraft`. Existing upstream settings are untouched; automatic migration is not implemented.

Steam detection searches standard native and Flatpak paths and libraryfolders.vdf; `STEAM_ROOT` and `DAYZ_PDRIVE_PATH` can override discovery. Windows still uses registry discovery. Non-Windows work drive defaults to `~/P`. Game prefixes retain backslashes, but extra build folder paths use native components.

Windows runs AddonBuilder, Binarize, BankRev and NavMeshGenerator from the selected DayZ Tools folder and is verified end to end: a real map was exported, built into `world.pbo` and `data.pbo`, and loaded in DayZDiag. On Linux those tools are invoked through Wine; the path translation is implemented but the full Binarize run has not been verified. macOS remains unexplored.
