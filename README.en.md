# RunReady

**RunReady** is a native Windows runtime environment inspector and repair assistant: it scans seven categories of runtimes read-only, shows what is missing, what to install, where it comes from and how it is verified after install, then installs missing components from official sources only after your confirmation. Native Rust + Slint UI — no browser or Node backend, no account, no telemetry, no uploaded inventory.

[**⬇ Download v1.2.2 — x64 installer (recommended)**](../../releases/download/v1.2.2/RunReady-1.2.2-x64-setup.exe) · [中文 README](README.md) · [All releases](../../releases) · [MSI](../../releases/download/v1.2.2/RunReady-1.2.2-x64.msi) · [Portable ZIP](../../releases/download/v1.2.2/RunReady-1.2.2-x64-portable.zip)

> Current release: **v1.2.2** (2026-12-30) · Windows 10 / 11 x64. Installers are not commercially code-signed yet, so SmartScreen may warn about an unknown publisher; choose "More info → Run anyway" and verify with `SHA256SUMS.txt` on the release page.

## Features

- **Read-only detection across 7 categories / 56 items**: C/C++ runtimes, language & framework runtimes, UI frameworks & browser engines, graphics/multimedia/AI, databases & Office, drivers & hardware interfaces, external tools & service dependencies. Tiered as common / on-demand / app-specific, with global search and status filters.
- **Safe installation**: A / B / C handling tiers; drivers and hardware interfaces are permanently read-only and are never installed automatically. Tier A flow: allowlisted official HTTPS source → local cache → SHA-256 when provided → Authenticode signature verification → elevated installer → full re-scan verification; a zero exit code without a verified component still counts as failure.
- **Batch install queue**: only missing or updatable Tier A items are selectable; confirmation lists sources, sizes, admin requirements, reboot needs and risk level; items run and verify one by one, and remaining items can be canceled anytime.
- **Software diagnostics**: pick an exe/dll, choose from installed software, or drag a file into the window to inspect PE imports and missing dependencies read-only; installed software rows show real program icons.
- **Independent rule-base updates**: the settings page has a built-in rule feed; "Check rule updates" is manual. Signed rule packages are verified with RSA-2048 + SHA-256, official-domain allowlist checks and read-only red-line checks, with a change preview and backup before applying. Local signed packages are also supported.
- **App updates**: "Check updates" in the header is clicked manually; when a newer release exists it shows the version number followed by an "Update" button. Installed builds download the new installer, verify it against `SHA256SUMS.txt`, then install over the current version and restart. Portable builds should download and replace the ZIP manually. Version discovery uses the latest stable GitHub Release and never polls automatically.
- **Custom checks**: add read-only exe / folder / Windows service checks stored locally; services are never started, stopped or reconfigured.
- **Offline packages & reports**: export/import hash-manifested offline installer bundles; export scan and diagnostic reports as JSON / HTML / CSV.
- **Portable & installed modes**: portable keeps data beside the exe; NSIS installs per-user to `%LOCALAPPDATA%\RuntimeEnvAssistant\`; WiX MSI installs per-machine to `Program Files\RunReady\` with runtime data under `%LOCALAPPDATA%\RuntimeEnvAssistant\`.
- **Languages**: choose Simplified Chinese or English during installation; English mode uses English across UI, prompts and reports; portable builds switch via `language.txt` (`en` or `zh`) beside the exe.
- **Single instance & close to exit**: only one window runs at a time; launching again restores and focuses the existing window. The tray icon is removed entirely, and the close button exits immediately; no anonymous statistics, no telemetry, no uploads.

## Install & data locations

- **NSIS installer**: per-user into `%LOCALAPPDATA%\RuntimeEnvAssistant\`, no admin required; UAC appears only when installing an actual runtime.
- **MSI installer**: per-machine into `Program Files\RunReady\`, admin required; user data goes to `%LOCALAPPDATA%\RuntimeEnvAssistant\`.
- **Portable**: unzip and run `runtime-env-assistant.exe`; data stays in `data\` and `logs\` beside the exe.

## Build

If the toolchain is not on PATH, add it in PowerShell first:

```powershell
$env:Path = "D:\A1\rust\cargo\bin;D:\AIBuildTools\VSBuildTools;" + $env:Path
cargo build --release
pwsh tools\embed-icon.ps1 -Exe target\release\runtime-env-assistant.exe
powershell -ExecutionPolicy Bypass -File data\build-installers.ps1 -Version 1.2.2
```

## Safety boundary

- Read-only scanning by default; no automatic app updates, no automatic rule updates, no collected or uploaded data.
- Every installation requires explicit UI confirmation; downloads use official allowlisted sources only, verify signatures and known SHA-256 hashes, and re-scan after install.
- Drivers / hardware interfaces are permanently read-only and never installed automatically.