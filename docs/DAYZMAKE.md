# Native signing backend

On Linux/macOS, signing invokes `dayzmake sign -f <privatekey> <pbo>` from PATH. On Windows the original DSSignFile remains the default. Set DAYZMAKE_PATH to an absolute executable path to opt in on any platform. Install dayzmake separately; no automatic download occurs.

Native signing retains existing signature files (including signatures by other authorities) rather than deleting them before a potentially failed command. Public key copying and output checks remain in the original build pipeline. Native signing is not yet a full replacement for AddonBuilder, WRP binarization, or the game geometry server. The real-key test requires DZ_SIGN_KEY and installed tools. Runtime verification with a real DayZ server remains pending.

CLI contract: https://github.com/bzed/dayzmake/blob/main/README.md
