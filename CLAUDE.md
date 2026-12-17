# Project context
This is my personal fork of PartyDeck (Rust), built on GuillermoAlfaro's fix/steam-controller-178 branch, which adds Steam Controller support. It's a Christmas gift for my girlfriend: couch co-op split-screen on my Steam Machine (SteamOS, two Steam Controllers).

## Current working setup
- Built with: cargo build --release -F download_deps
- The binary is copied into ~/Downloads/partydeck-v0.8.7-f-SteamOS-x86_64/ and launched from Steam (Gaming Mode) via that folder's GamingModeLauncher.sh as a non-Steam shortcut, with Steam Input ON.
- Settings that work: controller filter = All controllers; KBM support through custom Gamescope = OFF (gamescope-kbm not built).
- Two instances of Katana Zero run split-screen with both controllers working.
- SteamOS root is read-only; avoid needing system packages. If one is unavoidable, tell me so I can unlock it.
- Cellar (github.com/ArcticTweaK/Cellar) runs two Sober (Roblox) instances using sandboxes; Sober is installed system-wide as a Flatpak.

## Goals, in order
1. Build script that lays out the release folder so I don't copy files by hand.
2. Per-game Gamescope scaling filter (nearest/integer) for pixel-art games.
3. Per-instance audio output via PipeWire (TV for one player, Bluetooth headphones for the other).
4. When one instance closes, the remaining window fills the screen (KWin tiling script).
5. Different games per instance at the same time, including Flatpak apps like Sober for Roblox (borrow Cellar's sandbox approach).
6. Import/export saves between PartyDeck profiles and the normal Steam save location.

## How I want to work
- One goal at a time. Explain what you changed so I learn the codebase.
- Commit after each working change. Never break the currently working setup.
- I test in Gaming Mode with both controllers before moving on.
