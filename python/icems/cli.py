"""Command-line argument parser and entrypoint for icems."""

from __future__ import annotations

import argparse
import sys
from collections.abc import Sequence
from typing import Any

from . import PROTOCOL_VERSION, __version__, commands
from .http import Err

HELP_OVERVIEW = """\
Read-only CLI for the iCloudEMS student portal (v{proto}).

Academics:
  performance                  Attendance, dues, next classes/exams, results
  attendance [DATE]            Bars + target gap, or day log (today/yesterday/YYYY-MM-DD)
  timetable [DATE]             Weekly schedule (today/tomorrow/next/prev/YYYY-MM-DD)
  lms [SUBJECT]                Courses, syllabus materials, and assignments
  assignments                  Pending and submitted assignments
  enrollment                   Current class, credit limit, and registered courses

Exams & Grades:
  results [FILTER | save]      Marks across semesters, or save report card PDF
  seating                      Exam dates, rooms, and seat numbers
  admit-card [save [EXAM]]     Published admit cards and PDF download
  exam-form                    Open and current-year exam forms
  exams                        Online exams

Account, Fees & Services:
  login <contact> [OTP]        Sign in with phone or email OTP
  logout                       Remove saved session
  profile                      Personal details, registration slip, and session
  fees [RECEIPT_NO]            Dues, undertaking, paid receipts, NEFT, or receipt view
  calendar                     Holidays, events, and academic schedule
  notifications [ID]           Notifications and circulars (or read one by ID)
  feedback                     Course feedback, exit survey, and surveys
  mentorship                   Assigned proctor and meeting log
  grievance                    Grievance tickets
  requests                     Service and counselling requests
  medical-leave                Medical leave eligibility and applications
  placement                    Campus placement job drives
  certificates                 Available and applied certificates
  digilocker                   ABC / DigiLocker link status

Options:
  --json                       Print raw JSON response (any data command)
  -V, --version                Print version and protocol level
  -h, --help                   Show command help

Env:
  ICEMS_ACCOUNT                Named session account (default: default)
  ICEMS_TARGET                 Attendance target percentage (default: 75)
  ICEMS_APP_TOKEN              Override mobile client bearer token
  NO_COLOR                     Disable ANSI colors
"""


def build_parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--json", action="store_true", help="print raw JSON response")

    ap = argparse.ArgumentParser(
        prog="icems",
        usage="icems <command> [args]",
        description=HELP_OVERVIEW.format(proto=PROTOCOL_VERSION),
        formatter_class=argparse.RawDescriptionHelpFormatter,
        add_help=False,
    )
    ap.add_argument("-h", "--help", action="store_true", help="show help")
    ap.add_argument("-V", "--version", action="version", version=f"%(prog)s {__version__} (protocol {PROTOCOL_VERSION})")
    sub = ap.add_subparsers(dest="command", help=argparse.SUPPRESS, metavar="")

    def cmd(name: str, fn: Any, *args: tuple[str, dict[str, Any]], desc: str, has_json: bool = True) -> None:
        p = sub.add_parser(name, parents=[common] if has_json else [], description=desc)
        p.set_defaults(fn=fn)
        for arg, kw in args:
            p.add_argument(arg, **kw)

    cmd("login", commands.cmd_login, ("contact", {"help": "registered email or phone"}), ("otp", {"nargs": "?", "help": "OTP code (prompts if omitted)"}), desc="Sign in with OTP", has_json=False)
    cmd("logout", commands.cmd_logout, desc="Remove saved local session", has_json=False)
    cmd("profile", commands.cmd_profile, desc="Personal details, registration slip, and session")
    cmd("performance", commands.cmd_performance, desc="Attendance, dues, next classes/exams, and results")
    cmd("attendance", commands.cmd_attendance, ("date", {"nargs": "?", "metavar": "DATE", "help": "optional day (today, yesterday, YYYY-MM-DD)"}), desc="Attendance summary or daily log")
    cmd("timetable", commands.cmd_timetable, ("date", {"nargs": "?", "metavar": "DATE", "help": "optional week anchor (today, tomorrow, next, prev, YYYY-MM-DD)"}), desc="Weekly class timetable")
    cmd("results", commands.cmd_results, ("target", {"nargs": "*", "metavar": "ARG", "help": "filter query or 'save [sem] [path]'"}), desc="Exam marks and downloadable report card PDFs")
    cmd("seating", commands.cmd_seating, desc="Exam seating plan")
    cmd("admit-card", commands.cmd_admit_card, ("target", {"nargs": "*", "metavar": "ARG", "help": "'save [exam] [path]' to download PDF"}), desc="Admit card publish status and PDF download")
    cmd("exam-form", commands.cmd_exam_form, desc="Exam form windows and status")
    cmd("enrollment", commands.cmd_enrollment, desc="Class progression and registered courses")
    cmd("lms", commands.cmd_lms, ("subject", {"nargs": "?", "metavar": "SUBJECT", "help": "filter by code, name, or acronym"}), desc="Courses, materials, and assignments")
    cmd("assignments", commands.cmd_assignments, desc="Course and submitted assignments")
    cmd("fees", commands.cmd_fees, ("target", {"nargs": "*", "metavar": "RECEIPT", "help": "receipt ID/number to inspect"}), desc="Fee dues, undertaking, receipts, and NEFT")
    cmd("calendar", commands.cmd_calendar, desc="Holidays, events, and academic calendar")
    cmd("notifications", commands.cmd_notifications, ("id", {"nargs": "?", "metavar": "ID", "help": "circular ID to read full body"}), desc="Portal notifications and circulars")
    cmd("feedback", commands.cmd_feedback, desc="Feedback cycles, subjects, and surveys")
    cmd("mentorship", commands.cmd_mentorship, desc="Assigned mentor and meeting log")
    cmd("grievance", commands.cmd_grievance, desc="Grievance tickets")
    cmd("requests", commands.cmd_requests, desc="Service and counselling requests")
    cmd("medical-leave", commands.cmd_medical_leave, desc="Medical leave eligibility and records")
    cmd("exams", commands.cmd_exams, desc="Online exams")
    cmd("placement", commands.cmd_placement, desc="Placement drives")
    cmd("certificates", commands.cmd_certificates, desc="Certificates and requests")
    cmd("digilocker", commands.cmd_digilocker, desc="ABC / DigiLocker link status")
    return ap


def main(argv: Sequence[str] | None = None) -> None:
    ap = build_parser()
    args_in = list(sys.argv[1:] if argv is None else argv)
    if not args_in or args_in[0] in ("-h", "--help"):
        print(f"usage: icems <command> [args]\n\n{HELP_OVERVIEW.format(proto=PROTOCOL_VERSION)}", end="")
        return
    a = ap.parse_args(args_in)
    try:
        a.fn(a)
    except Err as e:
        sys.exit(f"error: {e}")
