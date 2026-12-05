# Native signing backend

On Linux/macOS, signing invokes `dayzmake sign -f <privatekey> <pbo>` from PATH. On Windows the original DSSignFile remains the default. Set DAYZMAKE_PATH to an absolute executable path to opt in on any platform. Install dayzmake separately; no automatic download occurs.

Native signing retains existing signature files (including signatures by other authorities) rather than deleting them before a potentially failed command. Public key copying and output checks remain in the original build pipeline. Native signing is not yet a full replacement for AddonBuilder, WRP binarization, or the game geometry server. The real-key test requires DZ_SIGN_KEY and installed tools. Runtime verification with a real DayZ server remains pending.

CLI contract: https://github.com/bzed/dayzmake/blob/main/README.md

## Native navmesh

Set exactly one of `DAYZ_NAVMESH_CAPTURE` (path to a complete, matching `.dzgeo` capture) or `DAYZ_NAVMESH_SERVER` (running DayZDiag geometry server, e.g. `127.0.0.1:36533`) before starting World Craft. The existing Generate Navmesh action then invokes dayzmake and saves the output in the map's navmesh folder. The operator must verify the geometry belongs to the selected map; incomplete captures may produce incomplete meshes. External server lifecycle is not managed by the editor. Without either variable Windows retains the original UI flow; other platforms show a setup error. Generation stages output separately and only publishes on successful exit. Rebuild the map afterward. See https://github.com/bzed/dayzmake/blob/main/docs/book/src/reference/navmesh.md. Live integration not yet tested.
