# Changelog

All notable changes to this project will be documented in this file.

The format is based on Keep a Changelog, and this project adheres to Semantic Versioning.

## [0.2.0] - 2026-12-18

### Changed
- Rewrote the CLI in Rust: one native binary with the same 25 commands, the same output and `--json` shapes, and the same config directory and session file format.
- Deprecated the Python `0.1.0` implementation and moved it to `python/` as a reference.
- Release workflow now builds binaries for Linux, macOS (Apple silicon and Intel), and Windows, and attaches them with `SHA256SUMS`.
- Regenerated the CLI and social preview images to match the Rust build.
- Fixed semicolon-optional legacy HTML entities (e.g. `&nbsp` in portal receipts) in the Rust HTML text extractor.
- Cached the LMS class/course catalog in `session.json` (`12 h` TTL) to avoid repeating slow `getClasses`/`getClassesLists` round-trips on `lms` and `assignments`.

## [0.1.0] - 2026-12-18

### Added
- Standard-library-only CLI (`icems`) for the iCloudEMS student portal (v3.2.8 protocol).
- Auth and identity: `login` (interactive TTY OTP prompt or positional OTP), `logout`, `profile` (refreshes `personaldetails`, `student_data`, registration slip, and session expiry).
- Academics and schedule: `performance`, `attendance` (sorted target bars, `PP`/`PR` safe-skip math, `CL`/`E` daily log), `timetable` (`today`/`tomorrow`/`next`/`prev`/`YYYY-MM-DD`, holiday/exam context on empty weeks), `lms`, `assignments`, `enrollment`.
- Exams and PDFs: `results` (attended semesters merged across sittings, cold-start fallback when portal dropdowns return empty, `sem1`–`sem8` filtering, report card PDF download via `results save`), `seating`, `admit-card` (`save` PDF download), `exam-form`, `exams`.
- Fees and services: `fees` (dues, undertaking, receipts across modules, NEFT claims, parsed HTML receipts), `calendar` (collapsed holiday/event spans), `notifications` (feed, circulars list, full circular reader), `feedback`, `mentorship`, `grievance`, `requests`, `medical-leave`, `placement`, `certificates`, `digilocker`.
- Offline unit test suite, CI across Python 3.9 and 3.13, and HTML/Chromium brand asset generator.

[0.1.0]: https://github.com/omsingh02/icems/releases/tag/v0.1.0
[0.2.0]: https://github.com/omsingh02/icems/releases/tag/v0.2.0
