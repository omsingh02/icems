<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme-banner-dark.png" />
    <img src="assets/readme-banner-light.png" alt="icems: Read-only CLI for the iCloudEMS student portal" width="540" />
  </picture>
</p>

<p align="center">
  <b>Attendance math, timetables, marks, fee receipts, and admit cards from the terminal.</b><br />
  One small Rust binary. Read-only client.
</p>

<p align="center">
  <a href="https://github.com/omsingh02/icems/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/omsingh02/icems/ci.yml?branch=main&label=CI&color=24292f" /></a>
  <a href="https://github.com/omsingh02/icems/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/omsingh02/icems?color=24292f" /></a>
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-rust-24292f" />
  <img alt="Single binary" src="https://img.shields.io/badge/install-single%20binary-24292f" />
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-24292f" /></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#usage">Usage</a> ·
  <a href="#commands">Commands</a> ·
  <a href="#privacy">Privacy</a>
</p>

<p align="center">
  <img src="assets/cli-preview.png" alt="icems terminal preview showing attendance target bars, merged semester results, and fee receipts" width="880" />
</p>

`icems` talks directly to the iCloudEMS mobile REST and PHP backends (`v3.2.8` protocol) from a single native binary. Useful defaults run out of the box with no configuration flags to remember.

## Why icems

| | iCloudEMS mobile app | `icems` |
|---|---|---|
| Attendance math | Shows raw present/total ratio | Computes exact classes needed or safe to skip per subject (`PP` + `PR`) |
| Broken dropdowns | `Performance` returns empty when `getClass` fails | Falls back across enrolled classes, sessions, and known exam types |
| Split exam results | Regular and debarred/re-sit sittings sit apart | Merges all attended semesters and sittings into one aligned table |
| Timetables & exams | Weekly grid shows blank on exam weeks | Explains blank weeks from exam seating and campus holidays |
| Fees & documents | Multi-screen taps and broken HTML views | Single fee ledger, parsed HTML receipts, and offline `%PDF` exports |
| Footprint | Expo + React Native APK | One native binary; no Python, Node, or other runtime to install |

> **Unofficial & read-only.** `icems` is an independent client targeting the iCloudEMS student portal (`com.icloudems.v2` v3.2.8), tested against Galgotias University (`GUSTUDENTAPP`). Mutating endpoints (QR attendance scanning, payments, form/feedback/grievance submissions, file uploads) are intentionally excluded.

> **Rust rewrite notice:** The CLI at the repository root is now written in Rust. The original Python `0.1.0` package has moved to [`python/`](python/) as a reference (existing `pipx` installs stay on `0.1.0`; install the Rust CLI via Cargo below — prebuilt Rust release archives start with the next tagged release).

## Install

**Prebuilt binary.** Each [GitHub Release](https://github.com/omsingh02/icems/releases/latest) attaches archives for Linux (x86_64), macOS (Apple silicon and Intel), and Windows (x86_64), plus `SHA256SUMS`. Unpack the archive and put `icems` on your `PATH`.

**From source.** Requires a recent stable [Rust toolchain](https://rustup.rs).

```bash
cargo install --git https://github.com/omsingh02/icems
```

Or from a local clone:

```bash
git clone https://github.com/omsingh02/icems.git
cd icems
cargo install --path .
```

## Auth

`icems` needs the mobile client bearer token in `~/.config/icems/app_token` or `ICEMS_APP_TOKEN`. Active sessions are stored at `~/.config/icems/session.json` (`0600` on Unix). `XDG_CONFIG_HOME` is respected; on Windows the base is `%USERPROFILE%\.config`.

```bash
icems login student@example.com      # sends OTP and prompts interactively
icems profile                        # verifies active token, details, and registration slip
icems logout                         # removes local session file
```

## Usage

```bash
icems performance                    # overview: attendance, fees, today's schedule, results
icems attendance                     # sorted bars + safe-skip math + today's slots
icems attendance yesterday           # day-wise slot status (also: today, YYYY-MM-DD)
icems timetable                      # current week merged periods (also: next, prev, YYYY-MM-DD)
icems results                        # all attended semesters in one aligned matrix
icems results sem1                   # filter to Semester I
icems results save                   # download published official report card PDFs
icems admit-card save                # download published admit card PDF
icems fees <receipt_no>              # inspect an itemized fee receipt
icems notifications <id>             # read full circular body and attachment URL
icems lms COA                        # match subject by code, name, or acronym
```

Pass `--json` to any data command to emit raw API responses.

## Commands

<details>
<summary>All 25 commands</summary>

| Command | Arguments | Description |
|---|---|---|
| `performance` | | Attendance, dues, next classes or exams, and results summary |
| `attendance` | `[DATE]` | Subject bars, target gap math, and today's classes, or day log |
| `timetable` | `[DATE]` | Weekly schedule with exam/holiday context on empty weeks |
| `lms` | `[SUBJECT]` | Deduplicated courses, syllabus materials, and assignments |
| `assignments` | | LMS and submitted assignments for the current academic year |
| `enrollment` | | Class progression, credit limit, and registered courses |
| `results` | `[FILTER \| save]` | Merged marks across semesters and report card PDF download |
| `seating` | | Exam dates, rooms, and seat numbers |
| `admit-card` | `[save [EXAM] [PATH]]` | Published admit card readiness and PDF download |
| `exam-form` | | Open and current-year exam form windows |
| `exams` | | Scheduled online exams |
| `login` | `<contact> [OTP]` | Sign in via email or phone OTP |
| `logout` | | Remove local session file |
| `profile` | | Personal details, registration slip, and session expiry |
| `fees` | `[RECEIPT_NO]` | Dues summary, undertaking, paid receipts, NEFT claims, and HTML receipts |
| `calendar` | | Campus holidays, events, and academic calendar spans |
| `notifications` | `[ID]` | Portal feed and circulars list, or full circular text by ID |
| `feedback` | | Feedback turns with subject/faculty lists, exit survey, and status |
| `mentorship` | | Assigned proctors and meeting log |
| `grievance` | | Submitted grievance tickets |
| `requests` | | Enabled request types, service requests, and counselling records |
| `medical-leave` | | Medical leave eligibility and records |
| `placement` | | Campus placement drives |
| `certificates` | | Available certificates, APAAR status, and applied requests |
| `digilocker` | | ABC / DigiLocker link status |

</details>

## Environment

| Variable | Default | Purpose |
|---|---|---|
| `ICEMS_ACCOUNT` | `default` | Named session profile stored under `~/.config/icems/accounts/<name>.json` |
| `ICEMS_TARGET` | `75` | Target attendance percentage used for attend/skip calculations |
| `ICEMS_APP_TOKEN` | | Client app bearer token override |
| `NO_COLOR` | | Set to disable ANSI terminal styling |

## Privacy

- **Domain-locked HTTP client:** `src/http.rs` rejects any target host outside `api.icloudems.com` and `*.icloudems.com`, and does not follow redirects.
- **Least privilege locally:** session JSON files are created with `0600` permissions under `$XDG_CONFIG_HOME/icems` on Unix. No passwords are kept; only server-issued JWTs and cached portal lookups are persisted.
- **No telemetry:** zero analytics, crash reporting, or background daemons.

## Development

```bash
cargo test
cargo clippy --all-targets
```

The original Python implementation is kept in [`python/`](python/) as a reference for behavior and output. It has its own tests (`cd python && python -m pytest -q`) and runs in CI.

Regenerate PNG/SVG brand assets in `assets/` (requires Chromium via `CHROMIUM_PATH` or `/usr/bin/chromium`, and local Inter / JetBrains Mono fonts):

```bash
python3 scripts/brand_assets.py
```

## License

[MIT](LICENSE) · Copyright (c) Om Singh
