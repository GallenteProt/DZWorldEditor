# Native platform groundwork

World Craft stores its own settings and cache separately from upstream: Windows `%LOCALAPPDATA%/DayZWorldCraft`, Linux `$XDG_DATA_HOME/dayz-world-craft` or `~/.local/share/dayz-world-craft`, macOS `~/Library/Application Support/DayZWorldCraft`. Existing upstream settings are untouched; automatic migration is not implemented.

Steam detection searches standard native and Flatpak paths and libraryfolders.vdf; `STEAM_ROOT` and `DAYZ_PDRIVE_PATH` can override discovery. Windows still uses registry discovery. Non-Windows work drive defaults to `~/P`. Game prefixes retain backslashes, but extra build folder paths use native components. Windows tool execution, Proton integration and dayzmake integration are still pending. No runtime parity claim.
