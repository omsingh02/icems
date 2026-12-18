<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme-banner-dark.png" />
    <img src="assets/readme-banner-light.png" alt="icems: Read-only CLI for the iCloudEMS student portal" width="540" />
  </picture>
</p>

<p align="center">
  <b>Attendance math, timetables, marks, fee receipts, and admit cards from the terminal.</b><br />
  Python 3.9+ standard library only. Read-only client.
</p>

<p align="center">
  <a href="https://github.com/omsingh02/icems/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/omsingh02/icems/ci.yml?branch=main&label=CI&color=24292f" /></a>
  <a href="https://github.com/omsingh02/icems/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/omsingh02/icems?color=24292f" /></a>
  <img alt="Python 3.9+" src="https://img.shields.io/badge/python-3.9%2B-24292f" />
  <img alt="Dependencies: zero" src="https://img.shields.io/badge/dependencies-none-24292f" />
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

`icems` talks directly to the iCloudEMS mobile REST and PHP backends (`v3.2.8` protocol) using only the Python standard library. Useful defaults run out of the box with no configuration flags to remember.

## Why icems

| | iCloudEMS mobile app | `icems` |
|---|---|---|
| Attendance math | Shows raw present/total ratio | Computes exact classes needed or safe to skip per subject (`PP` + `PR`) |
| Broken dropdowns | `Performance` returns empty when `getClass` fails | Falls back across enrolled classes, sessions, and known exam types |
| Split exam results | Regular and debarred/re-sit sittings sit apart | Merges all attended semesters and sittings into one aligned table |
| Timetables & exams | Weekly grid shows blank on exam weeks | Explains blank weeks from exam seating and campus holidays |
| Fees & documents | Multi-screen taps and broken HTML views | Single fee ledger, parsed HTML receipts, and offline `%PDF` exports |
| Dependencies | Expo + React Native APK | Zero third-party packages; runs anywhere Python 3.9+ is installed |

> **Unofficial & read-only.** `icems` is an independent client targeting the iCloudEMS student portal (`com.icloudems.v2` v3.2.8), tested against Galgotias University (`GUSTUDENTAPP`). Mutating endpoints (QR attendance scanning, payments, form/feedback/grievance submissions, file uploads) are intentionally excluded.

## Install

Requires Python 3.9+.

```bash
pipx install git+https://github.com/omsingh02/icems.git
```

Or from a local clone:

```bash
git clone https://github.com/omsingh02/icems.git
cd icems
pipx install -e .
```

## Auth

`icems` needs the mobile client bearer token in `~/.config/icems/app_token` or `ICEMS_APP_TOKEN`. Active sessions are stored at `~/.config/icems/session.json` (`0600`).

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
icems fees <receipt_no>                # inspect an itemized fee receipt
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

- **Domain-locked HTTP client:** `icems/http.py` rejects any target host outside `api.icloudems.com` and `*.icloudems.com`.
- **Least privilege locally:** session JSON files are written with `0600` permissions under `$XDG_CONFIG_HOME/icems`. No passwords are kept; only server-issued JWTs and cached portal lookups are persisted.
- **No telemetry:** zero analytics, crash reporting, or background daemons.

## Development

```bash
python -m compileall -q icems tests scripts
python -m pytest -q
```

Regenerate PNG/SVG brand assets in `assets/` (requires `/usr/bin/chromium` and local Inter / JetBrainsMono fonts):

```bash
python3 scripts/brand_assets.py
```

## License

[MIT](LICENSE) · Copyright (c) Om Singh
