# RunReady

**RunReady** is a native Windows runtime environment inspector and repair assistant: it scans seven categories of runtimes read-only, shows what is missing, what to install, where it comes from and how it is verified after install, then installs missing components from official sources only after your confirmation. Native Rust + Slint UI — no browser or Node backend, no account, no telemetry, no uploaded inventory.

[**⬇ Download v1.2.4 — x64 installer (recommended)**](../../releases/download/v1.2.4/RunReady-1.2.4-x64-setup.exe) · [中文 README](README.md) · [All releases](../../releases) · [MSI](../../releases/download/v1.2.4/RunReady-1.2.4-x64.msi) · [Portable ZIP](../../releases/download/v1.2.4/RunReady-1.2.4-x64-portable.zip)

> Current release: **v1.2.4** (2027-01-01) · Windows 10 / 11 x64. Installers are not commercially code-signed yet, so SmartScreen may warn about an unknown publisher; choose "More info → Run anyway" and verify with `SHA256SUMS.txt` on the release page.

## Features

- **Read-only detection across 7 categories / 56 items**: C/C++ runtimes, language & framework runtimes, UI frameworks & browser engines, graphics/multimedia/AI, databases & Office, drivers & hardware interfaces, external tools & service dependencies. Tiered as common / on-demand / app-specific, with global search and status filters (search filters live as you type; the × button clears it and returns to the previous page).
- **Keyboard shortcuts**: `Ctrl+F` focuses and selects the search box; `Esc` closes the open dialog, then clears search, then returns home; `F5` rescans (ignored while a dialog is open or an install queue is running).
- **Safe installation**: A / B / C handling tiers; drivers and hardware interfaces are permanently read-only and are never installed automatically. Tier A flow: allowlisted official HTTPS source → local cache → SHA-256 when provided → Authenticode signature verification → elevated installer → full re-scan verification; a zero exit code without a verified component still counts as failure, while a non-zero exit code with a verified component counts as success and keeps the exit code in the result. Confirmation dialogs warn if Windows has a pending restart; installed VC++ runtimes and WebView2 offer a detail-page "Repair / reinstall" action (VC++ uses Microsoft's official `/repair`). Components you do not want to update can be ignored from the detail page ("Ignore this update"): ignored items stop showing update prompts, are excluded from bulk selection and count as installed at the current version; the policy is stored in `data\settings.json` and can be restored from the detail page anytime.
- **Batch install queue**: only missing or updatable Tier A items are selectable; confirmation lists sources, sizes, admin requirements, reboot needs and risk level; items run and verify one by one, and remaining items can be canceled anytime. While one item installs, up to two following items are downloaded and verified in parallel in the background (no UAC prompt).
- **Software diagnostics**: pick an exe/dll, choose from installed software, or drag a file into the window to inspect PE imports and missing dependencies read-only; installed software rows show real program icons.
- **Independent rule-base updates**: the settings page has a built-in rule feed; "Check rule updates" is manual. Signed rule packages are verified with RSA-2048 + SHA-256, official-domain allowlist checks and read-only red-line checks, with a change preview and backup before applying. Local signed packages are also supported.
- **Official source health check**: "Check official sources" in Settings runs three read-only checks in one go: rule-base structure and safety red lines; every provider with live version detection is re-probed to confirm the latest version can be parsed; and every Tier A direct link is probed in parallel (Range GET with HEAD fallback, response headers only): HTTP status, final redirect host still on the allowlist, response is not an HTML page, suspiciously small payload warning, and whether the item uses SHA-256 + signature or signature only. winget / DISM items without a fixed direct link are reported as skipped. It downloads no full package and changes nothing; results are written to the log.
- **Signature and restore-point policy**: Authenticode verification requires a valid signature whose certificate Subject has CN or O exactly equal to the rule `publisher` (case- and whitespace-insensitive), and logs the certificate thumbprint. A system restore point is attempted once per batch; it may fail if System Protection is off or a point was already created within 24 hours, winget does not create one, and it is not a rollback guarantee.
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
pwsh -NoProfile -File tools\build-installers.ps1 -Version 1.2.4
```

The packaging script accepts `WIX_BIN` / `NSIS_EXE` environment variables to override the WiX 3.x and NSIS paths.

## Testing and release hygiene

- VM acceptance checklist: `docs\虚拟机验收清单.md` (clean Windows 10 / 11, no winget, offline, standard user, and more).
- The repository never contains the private rule-signing key (`*.pem` / `*.key` and similar are ignored); `data\` and `logs\` stay local.
- CI runs `cargo test --quiet`, `cargo build --release --quiet`, and the icon-embed step on a Windows runner.
- Before publishing a release, make sure the repository URLs in `src\app_update.rs` match the GitHub repo and the asset names (`RunReady-<version>-x64-setup.exe`, `SHA256SUMS.txt`).

## Safety boundary

- Read-only scanning by default; no automatic app updates, no automatic rule updates, no collected or uploaded data.
- Every installation requires explicit UI confirmation; downloads use official allowlisted sources only, verify signatures and known SHA-256 hashes, and re-scan after install.
- Drivers / hardware interfaces are permanently read-only and never installed automatically.