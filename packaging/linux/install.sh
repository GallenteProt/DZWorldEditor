#!/usr/bin/env bash
set -euo pipefail
src="$(cd -- "$(dirname -- "$0")" && pwd -P)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
dest="$HOME/.local/opt/DayZWorldCraft"
mkdir -p "$dest" "$data/applications"
install -m 755 "$src/DayZWorldCraft" "$dest/DayZWorldCraft"
install -m 644 "$src/LICENSE" "$dest/LICENSE"
cp -R "$src/assets" "$src/third-party" "$dest/"
# Escape characters significant in a quoted desktop Exec argument.
exe="$dest/DayZWorldCraft"
exe="${exe//\\/\\\\}"
exe="${exe//\"/\\\"}"
exe="${exe//\$/\\\$}"
exe="${exe//\`/\\\`}"
exe="${exe//%/%%}"
printf '[Desktop Entry]\nType=Application\nName=DayZ World Craft\nExec="%s"\nTerminal=false\nCategories=Graphics;3DGraphics;\n' "$exe" > "$data/applications/dayz-world-craft.desktop"
printf 'Installed: %s\n' "$dest/DayZWorldCraft"
