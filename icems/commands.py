"""Read-only CLI command implementations for iCloudEMS."""

from __future__ import annotations

import html
import json
import os
import re
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import date, datetime, timedelta
from types import SimpleNamespace
from typing import Any

from .http import (
    Err,
    api_post,
    call_bytes,
    call_raw,
    clear_session,
    context,
    find,
    login,
    main_post,
    need,
    post,
    save_session,
)
from .render import (
    api_rows,
    bar,
    collapse_spans,
    dump,
    format_results_summary,
    gap,
    grid,
    html_text,
    match_query,
    mins,
    money,
    paint,
    parse_day,
    slot_date,
    slot_from,
    slot_teacher,
    slot_title,
    slot_to,
    when,
)

DAYS = ("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")

ATT = "corecampus/student/attendance/ctrl_myattendance.php"
TT_BATCH = "corecampus/student/schedulerand/ctrl_tt_report.php"
TT_BRANCH = "corecampus/student/schedulerandV1/controller/ctrl_tt_report_data_v1.php"
RES = "corecampus/student/grades/new/save/myreportcardSave.php"
REPORT_CARD = "corecampus/student/grades/new/save/myreportcardController.php"
REPORT_CARD_PRINT = "corecampus/admin/reports/new/save/cutlist_marksheetSave.php"
SEAT = "corecampus/student/seating_arrangement/seating_arrangementSave.php"
FORM = "corecampus/student/school/Ctrl_examform.php"
ADMIT = "corecampus/student/grades/new/save/admitCardController.php"
ADMIT_PRINT = "corecampus/admin/reports/new/save/cutlist_reportSave.php"
CIRCULAR = "corecampus/admin/circular_new/save/studCircularList_save.php"
CIRCULAR_DETAIL = "corecampus/admin/circular_new/save/circular_reportSave.php"
FEES = "corecampus/student/fees/save/all_fees_save.php"
RECEIPT_GU = {
    "1": "corecampus/admin/reports/gu_receipt.php",
    "2": "corecampus/admin/reports/gu_hostel_receipt.php",
    "3": "corecampus/admin/reports/gu_transport_receipt.php",
}
RECEIPT_MREI = {
    "1": "corecampus/admin/reports/new_common_receipt.php",
    "2": "corecampus/admin/reports/new_common_hostel_receipt.php",
}
RECEIPT_MISC = "corecampus/admin/fees/new_common_miscellaneous_receipt.php"
RECEIPT_LEDGER = "corecampus/admin/reports/new_common_receipt_ledger.php"
ENROLL = "corecampus/student/school/common_course_reg_save.php"
PROFILE_SLIP = "corecampus/student/myprofile/myprofile_nw.php"
UNDERTAKING = "corecampus/student/fees/Controller/Ctrl_UndertakingStud.php"
NEFT = "corecampus/student/NEFTForm/ctrl_NEFT_Form.php"
FEEDBACK_SAVE = "corecampus/quiz/save_class_Feedback_Sha.php"
FEEDBACK_EXIT = "corecampus/quiz/ctrl_class_Feedback_Sha.php"
SURVEY_CLS = "corecampus/admin/new_survey/getClassesSurvey.php"
SURVEY_Q = "corecampus/student/new_survey/getClassesSurvey.php"
GRIEVANCE = "corecampus/student/grievance/grievance_student_manage.php"
MENTOR = "corecampus/student/proctor/save/proctor_communicationSave.php"
MENTOR_YR = "corecampus/admin/proctor/save/students_assigned_facultySave.php"
REQ = "corecampus/student/student_request_service/save/student_request_save.php"
ASSIGN = "corecampus/student/assignments/MY_ASSIGN_SAVE.php"
LMS = "corecampus/student/subjects/save/lms_studentSave.php"
PLACE = "corecampus/admin/placement_managment/save/placementmaster_save.php"
CERT = "corecampus/admin/certificate_angular/save/apply_certificateSave.php"
MED_LEAVE = "corecampus/student/attendance/new/save/apply_medical_leaveSave.php"
NAD = "corecampus/digilocker/nad_api.php"

FALLBACK_EXAMS = (
    {"id": "134", "exam_types": "Mid Term Examination(MTE)"},
    {"id": "133", "exam_types": "Internal Exam"},
    {"id": "12", "exam_types": "Internal Assessments (IAs)"},
    {"id": "132", "exam_types": "Practical"},
    {"id": "63", "exam_types": "End Term Examination (ETE)"},
)


def _account() -> str:
    return os.environ.get("ICEMS_ACCOUNT") or "default"


def _is_json(a: Any) -> bool:
    return bool(getattr(a, "json", False) or getattr(a, "raw", False))


def _target() -> float:
    raw = os.environ.get("ICEMS_TARGET", "75")
    try:
        val = float(raw)
    except ValueError as e:
        raise Err(f"invalid ICEMS_TARGET {raw!r}: expected number") from e
    if not 1.0 <= val <= 100.0:
        raise Err(f"invalid ICEMS_TARGET {raw!r}: must be between 1 and 100")
    return val


def _day(spec: str | None) -> date:
    try:
        return parse_day(spec)
    except ValueError as e:
        raise Err(f"invalid date {spec!r} (expected YYYY-MM-DD, today, yesterday, tomorrow, next, prev)") from e


def _pick(d: dict[str, Any], *keys: str, default: str = "") -> str:
    for k in keys:
        v = d.get(k)
        if v not in (None, ""):
            return str(v).strip()
    return default


def _full_name(d: dict[str, Any], *keys: tuple[str, ...]) -> str:
    for group in keys:
        parts = [str(d[k]).strip() for k in group if d.get(k) not in (None, "")]
        if parts:
            return " ".join(parts)
    return ""


def _kv(pairs: list[tuple[str, str]]) -> None:
    rows = [(k, " ".join(v.split())) for k, v in pairs if " ".join(v.split())]
    if not rows:
        return
    w = max(len(k) for k, _ in rows)
    for k, v in rows:
        print(f"  {k:<{w}}  {v}")


def _save_pdf(path: str, raw_b: bytes, label: str) -> None:
    idx = raw_b.find(b"%PDF")
    if idx == -1:
        raise Err(f"{label} PDF not returned: {raw_b[:200].decode(errors='replace')}")
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "wb") as f:
        f.write(raw_b[idx:])
    print(f"saved {path} ({len(raw_b) - idx} bytes)")


def _stud_data(me: dict[str, Any], safe: bool = True) -> dict[str, Any]:
    if not me.get("admno") or not me.get("br_id"):
        return {}
    p = {"admnum": me["admno"], "client": me["client"], "from": "app", "branch_id": me["br_id"], "is_future_class": "", "method": "student_data"}
    try:
        r = post(me, ENROLL, p, allow_empty=True)
        return r if isinstance(r, dict) else {}
    except Err:
        if not safe:
            raise
        return {}


def _year_bounds(year: str) -> tuple[str, str]:
    m = re.match(r"^(\d{4})\s*-\s*(\d{4})$", (year or "").strip())
    if m:
        return f"{m.group(1)}-07-01", f"{m.group(2)}-06-30"
    today = date.today()
    y0 = today.year if today.month >= 7 else today.year - 1
    return f"{y0}-07-01", f"{y0 + 1}-06-30"


def _sem_label_from_class(cls_name: str, fallback_cid: Any = "") -> str:
    m = re.search(r"\bsem(?:ester)?\s+([ivx0-9]+)\b", cls_name or "", re.IGNORECASE)
    if m:
        return f"Sem {m.group(1).upper()}"
    return str(cls_name or fallback_cid or "Class")


def _roman_rank(s: str) -> tuple[int, str]:
    m = re.search(r"\bsem(?:ester)?\s+([ivx0-9]+)\b", s, re.IGNORECASE)
    if not m:
        return (999, s)
    tok = m.group(1).upper()
    if tok.isdigit():
        return (int(tok), s)
    vals = {"I": 1, "V": 5, "X": 10}
    total = prev = 0
    for ch in reversed(tok):
        v = vals.get(ch, 0)
        total += -v if v < prev else v
        prev = v
    return (total or 999, s)


# --- auth & identity ---------------------------------------------------------


def cmd_login(a: Any) -> None:
    acc = _account()
    contact = a.contact.strip()
    otp = (a.otp or "").strip()
    if not otp:
        msg = login(contact, None, account=acc)
        if not sys.stdin.isatty():
            print(msg)
            return
        print(f"OTP sent to {contact}.")
        try:
            otp = input("OTP: ").strip()
        except EOFError as e:
            raise Err("missing OTP") from e
        if not otp:
            raise Err("missing OTP")
    res = login(contact, otp, account=acc)
    try:
        me = context(SimpleNamespace(account=acc), refresh_profile=True)
        prof = find(me["profile"], "result") or {}
        name = _full_name(prof, ("firstname", "middlename", "lastname"), ("name",), ("student_name",))
        if name and me.get("admno"):
            print(f"logged in as {name} ({me['admno']})")
            return
    except Err:
        pass
    print(res)


def cmd_logout(a: Any) -> None:
    acc = _account()
    suffix = f" ({acc})" if acc != "default" else ""
    print(f"logged out{suffix}" if clear_session(acc) else f"not logged in{suffix}")


def cmd_profile(a: Any) -> None:
    me = context(a, refresh_profile=True)
    need(me, "admno", "br_id")
    with ThreadPoolExecutor(2) as pool:
        f_stud = pool.submit(_stud_data, me, True)
        f_slip = pool.submit(
            call_raw,
            me["base"] + PROFILE_SLIP,
            {"admnum": me["admno"], "branch_id": me["br_id"], "client": me["client"], "from": "app", "action": "getStudentSlip", "method": "getStudentSlip"},
            me["tok"],
            PROFILE_SLIP,
            timeout=me["timeout"],
            retries=me["retries"],
        )
        stud, slip_html = f_stud.result(), f_slip.result()
    if _is_json(a):
        return dump({"personaldetails": me["profile"], "student_data": stud, "slip_html": slip_html})

    r = find(me["profile"], "result") or {}
    name = _full_name(r, ("firstname", "middlename", "lastname"), ("name",), ("student_name",)) or _pick(stud, "fullname")
    div = _pick(r, "division") or _pick(stud, "div", "division")
    cls = _pick(stud, "class") or _pick(r, "class_name") or str(me["class_id"] or "")
    class_div = " · ".join(x for x in (cls, div) if x)
    exp = time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime(me["claims"]["exp"]))
    print(paint("1", name or me["admno"]))
    _kv(
        [
            ("Admission No", str(me["admno"])),
            ("Roll No", str(me["rollno"] or "")),
            ("Program", _pick(r, "program_name", "prog_name", "course_name") or _pick(stud, "program", "program_name")),
            ("Class", class_div),
            ("Academic Year", str(me["year"] or "")),
            ("Father", _pick(r, "fathername", "father_name")),
            ("Mother", _pick(r, "mothername", "mother_name")),
            ("DOB", _pick(r, "dob")),
            ("Email", str(me["email"] or "")),
            ("Mobile", _pick(r, "mobile", "phone", "mobileno", "contact_no")),
            ("Session", f"{me['client']} · branch {me['br_id']} · expires {exp}"),
        ]
    )
    if lines := html_text(slip_html):
        print(f"\n{paint('1', 'Registration slip')}")
        for ln in lines:
            print(f"  {ln}")


# --- attendance & timetable --------------------------------------------------


def _render_day_attendance(days: dict[str, list[tuple[str, dict[str, Any]]]]) -> None:
    for day, slots in days.items():
        real = [(t, x) for t, x in slots if _pick(x, "subjectId", "sub_code", "subname")]
        if not real:
            continue
        n_pres = sum(1 for _, x in real if x.get("isPresent") is True or x.get("status") in ("P", "CL", "E"))
        n_abs = sum(1 for _, x in real if x.get("isPresent") is False or (x.get("status") == "A" and x.get("isPresent") is not True))
        counts = [paint("32", f"{n_pres} present")]
        if n_abs:
            counts.append(paint("31", f"{n_abs} absent"))
        other = len(real) - n_pres - n_abs
        if other:
            counts.append(f"{other} other")
        label, rel = when(date.fromisoformat(day))
        print(f"{paint('1', label)} · {rel}   {' · '.join(counts)}")
        for t, x in real:
            st = str(x.get("status") or "")
            if st == "P":
                mark = paint("32", "✓   ")
            elif x.get("isPresent") is True or st in ("CL", "E"):
                mark = paint("32", f"✓ {st:<2}")
            elif st == "A":
                mark = paint("31", "✗   ")
            else:
                mark = paint("33", f"{st or '?':<4}")
            kind = _pick(x, "lec_type")
            subj = _pick(x, "subjectId", "subname", "sub_code")
            print(f"  {mark}  {t.replace(' TO ', '–')}  {subj}" + (f" ({kind})" if kind else ""))


def _group_attendance(r: dict[str, Any]) -> list[dict[str, Any]]:
    subjects: dict[str, dict[str, Any]] = {}
    for x in (r.get("table") or {}).values():
        key = str(x.get("sub_code") or x.get("subname") or "")
        sub = subjects.setdefault(key, {"code": x.get("sub_code", ""), "name": x.get("subname", key), "parts": {}})
        sub["parts"][x["lec_type"]] = (int(x["AttdPre"]), int(x["AttdAll"]))
    for sub in subjects.values():
        counted = [p / d for p, d in sub["parts"].values() if d]
        sub["avg"] = sum(counted) / len(counted) * 100 if counted else 0.0
        sub["detail"] = " · ".join(f"{k} {p}/{d}" for k, (p, d) in sub["parts"].items())
    return list(subjects.values())


def cmd_attendance(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    p = {"from": "app", "admno": me["admno"], "client": me["client"], "branch_id": me["br_id"], "year": me["year"]}
    if a.date is not None:
        d = _day(a.date).isoformat()
        r = post(me, ATT, {**p, "method": "GetDailyReport", "from_date": d, "to_date": d})
        if _is_json(a):
            return dump(r)
        days = {
            day: sorted(slots.items())
            for day, slots in (r.get("AttendanceArray") or {}).items()
            if any(_pick(x, "subjectId", "sub_code", "subname") for x in slots.values())
        }
        if not days:
            return print(f"no attendance recorded for {d}")
        _render_day_attendance(days)
        return

    need(me, "class_id")
    today_s = date.today().isoformat()
    with ThreadPoolExecutor(2) as pool:
        f_cw = pool.submit(post, me, ATT, {**p, "method": "GetCourseWiseReport", "curyear": me["year"], "classid": me["class_id"]})
        f_dy = pool.submit(
            lambda: post(me, ATT, {**p, "method": "GetDailyReport", "from_date": today_s, "to_date": today_s}, allow_empty=True) or {}
        )
        r = f_cw.result()
        try:
            day_r = f_dy.result()
        except Err:
            day_r = {}
    if _is_json(a):
        return dump({"coursewise": r, "today": day_r})

    target_pct = _target()
    t = min(target_pct, 99.9) / 100.0
    end = r.get("endrow") or {}
    pre, tot = int(end.get("AttdPre", 0) or 0), int(end.get("AttdAll", 0) or 0)
    subjects = _group_attendance(r)

    def todo(parts: list[tuple[int, int]]) -> str:
        g = gap(parts, t)
        each = " of each" if len([1 for _, d in parts if d]) > 1 else ""
        return f"attend {g}{each}" if g > 0 else f"can miss {-g}{each}"

    span = f"{r.get('from_date')} – {r.get('to_date')}"
    print(f"{paint('1', 'Attendance  ' + span)}   (target {target_pct:g}%)")
    overall_pct = pre / tot * 100 if tot else 0.0
    print(f"Overall  {pre}/{tot} classes = {end.get('AttdPerc', round(overall_pct, 2))}%  {bar(overall_pct, 20)}  {todo([(pre, tot)])}")
    for name, below in ((f"Below {target_pct:g}%", True), ("On track", False)):
        group = sorted((x for x in subjects if (x["avg"] < target_pct) == below), key=lambda x: x["avg"])
        if group:
            print(f"\n{paint('1', f'{name} ({len(group)})')}")
        for x in group:
            colour = "31" if below else "32"
            pct = paint(colour, f"{x['avg']:>5.1f}%")
            print(f"  {paint(colour, bar(x['avg']))} {pct}  {todo(list(x['parts'].values())):<22} {x['name']}  {paint('2', x['detail'])}")
    print(paint("2", "\nSubject % = mean of PP and PR; 'of each' = that many classes in both."))

    today_days = {
        day: sorted(slots.items())
        for day, slots in (day_r.get("AttendanceArray") or {}).items()
        if any(_pick(x, "subjectId", "sub_code", "subname") for x in slots.values())
    }
    if today_days:
        print()
        _render_day_attendance(today_days)


def _fetch_timetable(me: dict[str, Any], mon: date) -> dict[str, Any]:
    p = {"from": "app", "empid": "", "br_id": me["br_id"], "admno": me["admno"], "client": me["client"], "acadyr": me["year"]}
    s = me["session"]
    if "tt_branchwise" not in s:
        f = post(me, TT_BRANCH, {**p, "method": "getbatchwisebranchwiseflow"})
        s["tt_branchwise"] = str(f.get("enble_batch_wise_course_flow")) == "1"
        save_session(s, me["account"])
    body = {
        **p,
        "action": "wdefault",
        "method": "getData",
        "room": "",
        "startDate": mon.isoformat(),
        "endDate": (mon + timedelta(days=6)).isoformat(),
    }
    primary = TT_BRANCH if s["tt_branchwise"] else TT_BATCH
    alt = TT_BATCH if s["tt_branchwise"] else TT_BRANCH
    try:
        r = post(me, primary, body)
    except Err:
        r = post(me, alt, body)
    if not isinstance(r, dict) or "emp_timetable" not in r:
        r_alt = post(me, alt, body, allow_empty=True)
        if isinstance(r_alt, dict) and "emp_timetable" in r_alt:
            return r_alt
    return r if isinstance(r, dict) else {}


def _fetch_seating(me: dict[str, Any]) -> list[dict[str, Any]]:
    def ask(act: str, **f: Any) -> dict[str, Any]:
        return (
            post(
                me,
                SEAT,
                {
                    "action": act,
                    "client": me["client"],
                    "from": "app",
                    "br_id": me["br_id"],
                    "acad_year": me["year"],
                    "admnum": me["admno"],
                    "admNoDisplay": me["admno"],
                    "rollno": me["rollno"] or "",
                    **f,
                },
                form=True,
                allow_empty=True,
            )
            or {}
        )

    real = lambda r, rows, key: [x[key] for x in (r.get(rows) or []) if x.get(key) and x[key] != "All"]
    sessions = real(ask("getMyExamSession"), "examSessionArray", "sessionNameStore")
    if not sessions:
        return []
    out: list[dict[str, Any]] = []
    with ThreadPoolExecutor(8) as pool:
        exams_by_ses = list(pool.map(lambda ses: (ses, real(ask("getMyExam", exam_session=ses), "myExamArray", "exam_name")), sessions))
        ses_exam = [(ses, ex) for ses, exs in exams_by_ses for ex in exs]
        dates_by_ex = list(
            pool.map(lambda se: (*se, real(ask("getMyExamDate", exam_session=se[0], exam_name=se[1]), "myExamDateArray", "exam_date")), ses_exam)
        )
        triples = [(ses, ex, d) for ses, ex, ds in dates_by_ex for d in ds]
        for chunk in pool.map(lambda t: ask("stud_seating_plan", exam_session=t[0], exam_name=t[1], exam_date=t[2]).get("arrange") or [], triples):
            out.extend(chunk)
    out.sort(key=lambda x: (x.get("exam_date", ""), x.get("exam_time", "")))
    return out


def _week_context(me: dict[str, Any], mon: date, sun: date) -> tuple[list[tuple[str, str]], list[dict[str, Any]]]:
    lo, hi = mon.isoformat(), sun.isoformat()
    with ThreadPoolExecutor(3) as pool:
        f_hol = pool.submit(api_post, me, "calendar/getholiday", {"br_id": me["br_id"], "fromdate": lo, "todate": hi, "lastmodifiedby": me["email"]})
        f_lms = pool.submit(
            post,
            me,
            LMS,
            {"client": me["client"], "From": "App", "action": "lmsCalendarData", "curyear": me["year"], "brid": me["br_id"], "admno": me["admno"]},
            allow_empty=True,
        )
        f_seat = pool.submit(_fetch_seating, me)
        notes: list[tuple[str, str]] = []
        try:
            for x in api_rows(f_hol.result()):
                d = _pick(x, "date", "holiday_date", "from_date")[:10]
                lbl = _pick(x, "description", "holiday_name", "title", "name")
                if lo <= d <= hi and lbl:
                    notes.append((d, lbl))
        except Err:
            pass
        try:
            lms_cal = f_lms.result() or {}
            for x in (lms_cal.get("calendarData") or []) + (lms_cal.get("holidays") or []):
                if not isinstance(x, dict):
                    continue
                d = _pick(x, "date", "cal_date", "start_date", "from_date")[:10]
                lbl = _pick(x, "calDesc", "description", "title", "name", "type", "dayType")
                if lo <= d <= hi and lbl and lbl.lower() not in ("instructional day", "working day"):
                    notes.append((d, lbl))
        except Err:
            pass
        try:
            exams = [x for x in f_seat.result() if lo <= str(x.get("exam_date") or "")[:10] <= hi]
        except Err:
            exams = []
    uniq = sorted(set(notes))
    return collapse_spans(uniq), exams


def cmd_timetable(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    d = _day(a.date)
    mon = d - timedelta(days=d.weekday())
    sun = mon + timedelta(days=6)
    r = _fetch_timetable(me, mon)
    tt = r.get("emp_timetable") or {}
    days = [(day, sorted(tt.get(day) or [], key=slot_from)) for day in DAYS]
    n = sum(len(es) for _, es in days)
    if _is_json(a):
        return dump(r)

    head = f"Week of {mon.day} {mon:%b} – {sun.day} {sun:%b %Y}"
    if not n:
        print(f"{paint('1', head)}   no regular classes")
        cal_notes, exams = _week_context(me, mon, sun)
        for span, lbl in cal_notes:
            print(f"  {span}  {lbl}")
        if exams:
            print(f"\n{paint('1', 'Scheduled exams this week')}")
            for x in exams:
                label, rel = when(date.fromisoformat(x["exam_date"]))
                print(
                    f"  {label}  {x['exam_time'][:5]}–{x['exam_to_time'][:5]}  {x['subject_name']}  "
                    f"room {x['room_no']} · seat {x['seat_no']}  {paint('2', rel)}"
                )
        return

    print(f"{paint('1', head)}   {n} periods")
    for _, es in days:
        if not es:
            continue
        blocks: list[dict[str, Any]] = []
        for e in es:
            last = blocks[-1] if blocks else None
            key = (slot_title(e), e.get("lectType", ""), e.get("roomno", ""), slot_teacher(e))
            if last and last["key"] == key and mins(slot_from(e)) - mins(last["to"]) <= 10:
                last["to"], last["n"] = slot_to(e), last["n"] + 1
            else:
                blocks.append({"key": key, "from": slot_from(e), "to": slot_to(e), "n": 1})
        label, rel = when(date.fromisoformat(slot_date(es[0])))
        print(f"\n{paint('1', label)} · {rel}   {len(es)} periods, {slot_from(es[0])}–{slot_to(es[-1])}")
        for b in blocks:
            name, kind, room, who = b["key"]
            times = f" ×{b['n']}" if b["n"] > 1 else ""
            meta = " · ".join(x for x in (room, who) if x)
            print(f"  {b['from']}–{b['to']}  {name} ({kind}){times}" + (f"   {meta}" if meta else ""))
    free = [day for day, es in days if not es]
    if free:
        print(f"\nNo classes: {', '.join(free)}")


# --- exams & grades ----------------------------------------------------------


def _sem_numbers(stud: dict[str, Any], me: dict[str, Any]) -> list[str]:
    nums: set[int] = set()
    for p in stud.get("prev_details") or []:
        rank = _roman_rank(str(p.get("class") or ""))[0]
        if rank < 99:
            nums.add(rank)
    cur_rank = _roman_rank(str(stud.get("class") or ""))[0]
    if cur_rank < 99:
        nums.add(cur_rank)
    elif str(me.get("sem") or "").isdigit():
        nums.add(int(me["sem"]))
    if not nums:
        return ["1", "2"]
    return [str(i) for i in range(1, max(nums) + 1)]


def _available_report_cards(me: dict[str, Any], stud: dict[str, Any]) -> list[dict[str, Any]]:
    sems = _sem_numbers(stud, me)

    def probe(sem_num: str) -> dict[str, Any] | None:
        try:
            r = post(
                me,
                REPORT_CARD,
                {
                    "from": "app",
                    "method": "SubmitForm",
                    "user_id": me["admno"],
                    "br_id": me["br_id"],
                    "client": me["client"],
                    "exam_session": "all",
                    "source": "",
                    "admnum": me["admno"],
                    "semesterNumeric[]": sem_num,
                },
                form=True,
                allow_empty=True,
            )
        except Err:
            return None
        if isinstance(r, dict) and r.get("isResultPublish") and r.get("tempDataArray"):
            return {"sem_num": sem_num, **r}
        return None

    with ThreadPoolExecutor(6) as pool:
        return [x for x in pool.map(probe, sems) if x]


def _save_report_cards(me: dict[str, Any], cards: list[dict[str, Any]], filt: str, out_path: str) -> None:
    if filt:
        cards = [c for c in cards if match_query(filt, f"sem{c['sem_num']}", f"sem {c['sem_num']}", str(c.get("acad_year", "")))]
    if not cards:
        raise Err("no downloadable official report card PDFs found" + (f" matching {filt!r}" if filt else ""))
    if out_path and len(cards) > 1:
        cards = [cards[-1]]
    for c in cards:
        raw_b = call_bytes(
            me["base"] + REPORT_CARD_PRINT,
            {
                "from": "app",
                "action": "searchNow",
                "marksheet_type": str(c.get("marksheet_type") or ""),
                "this_type": "byStudLogin",
                "sub_exam_typeAA": str(c.get("sub_exam_typeAA") or ""),
                "class_id": str(c.get("class_id") or ""),
                "acad_year": str(c.get("acad_year") or ""),
                "admno": me["admno"],
                "br_id": me["br_id"],
                "client": me["client"],
                "user_id": me["admno"],
            },
            me["tok"],
            REPORT_CARD_PRINT,
            form=True,
            timeout=me["timeout"],
            retries=me["retries"],
        )
        dest = out_path or f"report-card-sem{c['sem_num']}.pdf"
        _save_pdf(dest, raw_b, f"Sem {c['sem_num']} report card")


def _parse_results_save(tokens: list[str]) -> tuple[str, str]:
    if not tokens:
        return "", ""
    if len(tokens) == 1:
        tok = tokens[0]
        if tok.lower().endswith(".pdf") or os.sep in tok:
            return "", tok
        return tok, ""
    return " ".join(tokens[:-1]), tokens[-1]


def _result_year_candidates(me: dict[str, Any], stud: dict[str, Any], ask: Any) -> tuple[list[str], dict[str, list[dict[str, Any]]], str]:
    prev = stud.get("prev_details") or []
    explicit_years = {str(p.get("academic_year") or "").strip() for p in prev if p.get("academic_year")}
    if me.get("year"):
        explicit_years.add(str(me["year"]))
    if not explicit_years:
        idx = ask("index") or {}
        explicit_years = {str(x.get("acadyear") or "") for x in (idx.get("all_academic_year") or [])[:2] if x.get("acadyear")}
    years = sorted(explicit_years, reverse=True)
    default_div = _pick(find(me["profile"], "result") or {}, "division") or _pick(stud, "div", "division")

    by_year: dict[str, list[dict[str, Any]]] = {y: [] for y in years}
    if me.get("class_id") and me.get("year") in by_year:
        by_year[str(me["year"])].append(
            {
                "class_id": str(me["class_id"]),
                "sem_disp_name": _sem_label_from_class(_pick(stud, "class") or (f"Sem {me['sem']}" if me.get("sem") else ""), me["class_id"]),
                "div": default_div,
            }
        )
    for p in prev:
        cid = str(p.get("classid") or "")
        if not cid:
            continue
        cls_item = {
            "class_id": cid,
            "sem_disp_name": _sem_label_from_class(_pick(p, "class"), cid),
            "div": _pick(p, "div") or default_div,
        }
        yr = str(p.get("academic_year") or "").strip()
        target_years = [yr] if yr in by_year else years
        for ty in target_years:
            if not any(x["class_id"] == cid for x in by_year[ty]):
                by_year[ty].append(cls_item)
    return years, by_year, default_div


def _keep_fallback_session(name: str, stud_class: str) -> bool:
    low, cls_low = name.lower(), stud_class.lower()
    for bad in ("phd", "graduating", "international", "test"):
        if bad in low and bad not in cls_low:
            return False
    return True


def _discover_year_plans(
    me: dict[str, Any],
    y: str,
    fallback_classes: list[dict[str, Any]],
    default_div: str,
    stud_class: str,
    extra_sessions: list[dict[str, Any]],
    ask: Any,
    pool: ThreadPoolExecutor,
) -> list[dict[str, Any]]:
    have = (ask("allExamSession", acad_year=y) or {}).get("getMyExamSession") or []
    known = {x.get("idsubexam") for x in have if x.get("idsubexam")}
    sessions = have + [x for x in extra_sessions if x.get("academicYear") == y and x.get("idsubexam") not in known]
    if not sessions:
        return []

    def expand(parents: list[dict[str, Any]], key: str, fn: Any) -> list[dict[str, Any]]:
        return [{**p, key: kid} for p, kids in zip(parents, pool.map(fn, parents)) for kid in kids]

    todo = expand([{}], "ses", lambda _: sessions)
    todo = expand(todo, "cls", lambda p: (ask("getClass", acad_year=y, exam_session=p["ses"]["idsubexam"]) or {}).get("getMyClass") or [])
    if todo:
        todo = expand(todo, "div", lambda p: (ask("getDivision", class_id=p["cls"]["class_id"]) or {}).get("getMyDevision") or [])
        todo = expand(
            todo,
            "exam",
            lambda p: (ask("getMyExam", class_id=p["cls"]["class_id"], acad_year=y, division=p["div"]["division"]) or {}).get("datalist") or [],
        )
    if todo:
        return todo

    # Server dropdowns (getClass/getDivision/getMyExam) intermittently return [] (confirmed v3.2.8);
    # probe enrolled classes with likely regular/debarred sessions and core exam IDs cleanly.
    cand_sessions = [s for s in sessions if _keep_fallback_session(str(s.get("subexamname") or ""), stud_class)] or sessions
    return [
        {
            "ses": ses,
            "cls": {"class_id": cls["class_id"], "sem_disp_name": cls["sem_disp_name"]},
            "div": {"division": cls.get("div") or default_div},
            "exam": dict(ex),
        }
        for ses in cand_sessions
        for cls in fallback_classes
        for ex in FALLBACK_EXAMS
    ]


def cmd_results(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    tokens = list(getattr(a, "target", None) or [])
    if tokens and tokens[0].lower() == "save":
        filt_save, out_path = _parse_results_save(tokens[1:])
        stud = _stud_data(me)
        cards = _available_report_cards(me, stud)
        return _save_report_cards(me, cards, filt_save, out_path)

    ask = lambda act, **f: post(
        me,
        RES,
        {"action": act, "admnum": me["admno"], "from": "app", "client": me["client"], "branch_id": me["br_id"], "br_id": "", **f},
        form=True,
    )

    with ThreadPoolExecutor(24) as pool:
        f_stud = pool.submit(_stud_data, me, True)
        f_form = pool.submit(
            lambda: (
                post(
                    me,
                    FORM,
                    {
                        "admnum": me["admno"],
                        "branch_id": me["br_id"],
                        "client": me["client"],
                        "current_acad_yr": me["year"] or "",
                        "flag": "1",
                        "from": "app",
                        "selectedclassid": me["class_id"] or "",
                    },
                    allow_empty=True,
                )
                or {}
            ).get("subex")
            or []
        )
        stud = f_stud.result()
        f_cards = pool.submit(_available_report_cards, me, stud)
        try:
            extra_sessions = f_form.result()
        except Err:
            extra_sessions = []

        years, by_year, default_div = _result_year_candidates(me, stud, ask)
        plans = me["session"].setdefault("plans", {})
        stud_class = _pick(stud, "class")
        found: list[dict[str, Any]] = []
        seen_items: set[str] = set()
        dirty = False

        for y in years:
            ckey = f"v2:{y}"
            cached = plans.get(ckey)
            if cached and cached.get("todo") and time.time() - cached.get("at", 0) < 12 * 3600:
                todo = cached["todo"]
            else:
                todo = _discover_year_plans(me, y, by_year.get(y, []), default_div, stud_class, extra_sessions, ask, pool)
            if not todo:
                todo = (cached or {}).get("todo") or []
            if not todo:
                continue

            rows = list(
                pool.map(
                    lambda p, yr=y: ask(
                        "searchNow",
                        class_id=p["cls"]["class_id"],
                        acad_year=yr,
                        div_id=p["div"]["division"],
                        exam_session=p["ses"]["idsubexam"],
                        exam_id=p["exam"]["id"],
                        result_with_scheme="0",
                    ),
                    todo,
                )
            )
            hits: list[tuple[str, str, str]] = []
            for p, r in zip(todo, rows):
                if isinstance(r, list) and r:
                    hits.append((str(p["ses"]["idsubexam"]), str(p["cls"]["class_id"]), str(p["div"]["division"])))
                    item_key = json.dumps([y, p["cls"]["sem_disp_name"], p["exam"]["exam_types"], r], sort_keys=True)
                    if item_key not in seen_items:
                        seen_items.add(item_key)
                        found.append(
                            {
                                "year": y,
                                "session": p["ses"]["subexamname"],
                                "class": p["cls"]["sem_disp_name"],
                                "exam": p["exam"]["exam_types"],
                                "rows": r,
                            }
                        )
            # Cache working (session, class, div) sittings with all core exams so new components still appear immediately.
            if hits and (not cached or time.time() - cached.get("at", 0) >= 12 * 3600):
                hit_set = set(hits)
                pruned = [
                    p
                    for p in todo
                    if (str(p["ses"]["idsubexam"]), str(p["cls"]["class_id"]), str(p["div"]["division"])) in hit_set
                ]
                plans[ckey] = {"at": time.time(), "todo": pruned}
                dirty = True

        if dirty:
            save_session(me["session"], me["account"])
        cards = f_cards.result()

    filt = " ".join(tokens).strip()
    if filt:
        found = [
            b
            for b in found
            if match_query(filt, b["year"], b["class"], b["session"], b["exam"])
            or any(match_query(filt, str(r.get("subject_code", "")), str(r.get("subject_name", ""))) for r in b["rows"])
        ]

    if _is_json(a):
        return dump({"results": found, "report_cards": [{"sem": c["sem_num"], "acad_year": c.get("acad_year")} for c in cards]})
    if not found:
        print("no results found" + (f" matching {filt!r}" if filt else ""))
    else:
        found.sort(key=lambda b: (b["year"], _roman_rank(b["class"]), b["session"]))
        print(format_results_summary(found))
    if cards:
        sems_s = ", ".join(f"Sem {c['sem_num']}" for c in cards)
        print(f"\n{paint('2', f'Official report card PDFs available: {sems_s}  (run `icems results save`)')}")


def cmd_seating(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    out = _fetch_seating(me)
    if _is_json(a):
        return dump(out)
    if not out:
        return print("no seating plan published")
    same = len({(x["room_no"], x["seat_no"]) for x in out}) == 1
    print(f"{paint('1', 'Exam seats')} · {', '.join(dict.fromkeys(x['exam_name'] for x in out))}")
    if same:
        print(f"Room {out[0]['room_no']} · seat {out[0]['seat_no']} for all {len(out)} papers\n")
    for x in out:
        label, rel = when(date.fromisoformat(x["exam_date"]))
        seat = "" if same else f"   room {x['room_no']} · seat {x['seat_no']}"
        print(f"  {label}  {x['exam_time'][:5]}–{x['exam_to_time'][:5]}  {x['subject_name']} ({x['sub_code']}){seat}   {paint('2', rel)}")


def _probe_admit_cards(
    me: dict[str, Any], ask: Any, sessions: list[str], cid: str, exams: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    published: list[dict[str, Any]] = []
    if not sessions or not cid or not exams:
        return published

    def probe(ses_name: str, ex: dict[str, Any]) -> dict[str, Any] | None:
        sub = ask(
            "SubmitForm",
            student_class=me["class_id"] or cid,
            current_acad_yr=me["year"] or "",
            admitCardForExamType=ses_name,
            semesterNumeric=cid,
            **{"exam_component[]": ex.get("id", "")},
            admitCardCourseDisplay="1",
            submit="Submit",
        )
        rows = (sub or {}).get("finalClassListArray") or []
        if not rows:
            return None
        return {"session": ses_name, "exam": ex, "row": rows[0]}

    pairs = [(ses_name, ex) for ses_name in sessions for ex in exams]
    with ThreadPoolExecutor(8) as pool:
        for res in pool.map(lambda p: probe(*p), pairs):
            if res:
                published.append(res)
    return published


def cmd_admit_card(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    ask = lambda m, **f: post(
        me,
        ADMIT,
        {"from": "app", "method": m, "admnum": me["admno"], "user_id": me["admno"], "br_id": me["br_id"], "client": me["client"], **f},
        form=True,
        allow_empty=True,
    )
    sems = ask("showSemester") or {}
    all_sessions = [x.get("sessionNameStore") for x in (sems.get("sessionNameStore") or []) if x.get("sessionNameStore")]
    yr = str(me.get("year") or "")
    rel_sessions = [s for s in all_sessions if yr and yr in s] or (all_sessions[:2] if all_sessions else [])
    ses_name = rel_sessions[0] if rel_sessions else ""
    cls = ask("showClasses", exam_session=ses_name) if ses_name else {}
    classes = (cls or {}).get("selectedClassNameArray") or []
    cid = (
        str(me["class_id"])
        if any(str(c.get("class_id")) == str(me["class_id"]) for c in classes)
        else str(classes[0].get("class_id") if classes else me["class_id"] or "")
    )
    ses = ask("showSession", examsession=ses_name, semesterNumeric=cid) if ses_name and cid else {}
    exams = (ses or {}).get("examNameArray") or []

    tokens = list(getattr(a, "target", None) or [])
    if tokens and tokens[0].lower() == "save":
        want, out_path = _parse_results_save(tokens[1:])
        want_l = (want or "ETE").lower()
        picked = [
            x
            for x in exams
            if want_l in (x.get("componentName") or x.get("id") or "").lower()
        ] or (exams[:1] if not want else [])
        if not picked:
            raise Err(f"no exam component matching {want!r} in {ses_name}")
        pub = _probe_admit_cards(me, ask, rel_sessions or ([ses_name] if ses_name else []), cid, picked)
        if not pub:
            raise Err(f"no admit card published for {ses_name} ({want or picked[0].get('componentName', '')})")
        row = pub[0]["row"]
        ex_name = (pub[0]["exam"].get("componentName") or want or "admit-card").strip()
        sub_ex = row.get("subexamtype_admitcard")
        if isinstance(sub_ex, list):
            sub_ex = sub_ex[0] if len(sub_ex) == 1 else json.dumps(sub_ex)
        raw_b = call_bytes(
            me["base"] + ADMIT_PRINT,
            {
                "from": "app",
                "action": "printMe",
                "printFrom": "studentLogin",
                "myAction": "printMyAdmitCard",
                "att_min_per": str(row.get("att_min_per") or ""),
                "date_opt": str(row.get("date_opt") or ""),
                "date_from": str(row.get("att_from_date") or ""),
                "date_to": str(row.get("att_to_date") or ""),
                "sem_type": str(row.get("sem_type") or ""),
                "this_ass_type": str(row.get("this_ass_type") or ""),
                "acad_year": str(row.get("acad_year") or ""),
                "admitCardForExamType": str(row.get("admitCardForExamType") or ""),
                "admitCardForExamType_sessionNameStore": str(row.get("admitCardForExamType_sessionNameStore") or ""),
                "print_type": str(row.get("print_type") or ""),
                "marksheet_type": str(row.get("marksheet_type") or ""),
                "admno": me["admno"],
                "br_id": me["br_id"],
                "class_id": str(row.get("class_id") or ""),
                "client": me["client"],
                "admitCardCourseDisplay": str(row.get("admitCardCourseDisplay") or "1"),
                "subexamtype_admitcard": str(sub_ex or ""),
                "exam_type": str(row.get("exam_type") or ""),
                "report_status": str(row.get("report_status") or ""),
            },
            me["tok"],
            ADMIT_PRINT,
            form=True,
            timeout=me["timeout"],
            retries=me["retries"],
        )
        slug = re.sub(r"[^a-z0-9]+", "-", ex_name.lower()).strip("-") or "exam"
        return _save_pdf(out_path or f"admit-card-{slug}.pdf", raw_b, "admit card")

    published = _probe_admit_cards(me, ask, rel_sessions, cid, exams)
    if _is_json(a):
        return dump({"sessions": rel_sessions, "classes": classes, "components": exams, "published": published})

    print(f"{paint('1', 'Active session')}: {', '.join(rel_sessions) or 'none'}")
    cls_desc = ", ".join(f"{c.get('sem_disp_name', cid)}" for c in classes) or "none"
    print(f"  Class       {cls_desc}")
    if published:
        print(f"\n{paint('1', 'Published admit cards')}")
        for p in published:
            ex_lbl = (p["exam"].get("componentName") or p["exam"].get("id") or "").strip()
            print(f"  {paint('32', 'ready')}  {ex_lbl}  ({p['session']})")
        print(paint("2", "\nRun `icems admit-card save` to download PDF."))
    else:
        comps = ", ".join(str(x.get("componentName", "")).strip() for x in exams if x.get("componentName")) or "none"
        print(f"  Components  {comps}")
        print(paint("2", "  No admit card currently published."))


def cmd_exam_form(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    r = post(
        me,
        FORM,
        {
            "admnum": me["admno"],
            "branch_id": me["br_id"],
            "client": me["client"],
            "current_acad_yr": me["year"],
            "flag": "1",
            "from": "app",
            "selectedclassid": me["class_id"] or "",
        },
    )
    if _is_json(a):
        return dump(r)

    today_s = date.today().isoformat()
    subex = [
        x
        for x in (r.get("subex") or [])
        if str(x.get("startDate") or "") not in ("", "0000-00-00", "1970-01-01")
        and str(x.get("endDate") or "") not in ("", "0000-00-00", "1970-01-01")
    ]
    current = [
        x
        for x in subex
        if x.get("academicYear") == me["year"] or str(x.get("startDate")) <= today_s <= str(x.get("endDate"))
    ] or subex[:8]

    if not current:
        print("no current exam forms")
    else:
        rows = [["Session", "Year", "Window", "Status"]]
        for x in current:
            sd, ed = str(x.get("startDate", "")), str(x.get("endDate", ""))
            st = paint("32", "OPEN") if sd <= today_s <= ed else ("upcoming" if sd > today_s else "closed")
            rows.append([str(x.get("subexamname", "")), str(x.get("academicYear", "")), f"{sd}..{ed}", st])
        print("\n".join(grid(rows)))
    for x in r.get("mainex") or []:
        if x.get("mainexamname"):
            print(f"Main exam: {x['mainexamname']}")


def cmd_enrollment(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    stud = _stud_data(me, safe=False)
    cid = _pick(stud, "classid") or str(me["class_id"] or "")
    yr = _pick(stud, "acad_yr", "academic_year") or str(me["year"] or "")
    slip_p = {"admno": me["admno"], "client": me["client"], "from": "app", "branch_id": me["br_id"], "is_future_class": "", "classid": cid, "acad_yr": yr, "method": "get_slip_data"}
    crs_p = {"admnum": me["admno"], "client": me["client"], "from": "app", "branch_id": me["br_id"], "classid": cid, "acad_yr": yr, "method": "my_course_data"}
    with ThreadPoolExecutor(2) as pool:
        f_slip = pool.submit(post, me, ENROLL, slip_p, False, True)
        f_crs = pool.submit(post, me, ENROLL, crs_p, False, True)
        slip = f_slip.result() or {}
        try:
            my_crs = f_crs.result() or {}
        except Err:
            my_crs = {}
    if _is_json(a):
        return dump({"student_data": stud, "slip_data": slip, "my_course_data": my_crs})

    limit = stud.get("my_classcredit_limit") or ""
    head = f"{stud.get('fullname', me['admno'])} · {stud.get('admissionno', me['admno'])} · {stud.get('class', cid)}"
    print(paint("1", head))
    if prev := stud.get("prev_details") or []:
        prev_s = ", ".join(f"{_pick(p, 'class')} ({_pick(p, 'div')})" for p in prev if p.get("class"))
        if prev_s:
            print(f"  Previous classes  {prev_s}")
    courses = (slip.get("courselist") if isinstance(slip, dict) else None) or (my_crs.get("my_course") if isinstance(my_crs, dict) else None) or []
    grouped: dict[tuple[str, str], dict[str, Any]] = {}
    for c in courses:
        if not isinstance(c, dict):
            continue
        code = _pick(c, "sub_code", "subject_code", "SubCode")
        name = _pick(c, "sub_name", "subject_name", "SubName", "subname")
        g = grouped.setdefault((code, name), {"code": code, "name": name, "types": [], "credits": 0.0, "date": ""})
        lt = _pick(c, "lec_type", "lect_type", "LectType", "course_type")
        if lt and lt not in g["types"]:
            g["types"].append(lt)
        cr = _pick(c, "sub_credit", "credits", "credit", default="0")
        try:
            g["credits"] = max(g["credits"], float(cr))
        except ValueError:
            pass
        dt = _pick(c, "FinalizedDate", "datetime")[:10]
        if dt and not g["date"]:
            g["date"] = dt

    print(f"\n{paint('1', f'Registered courses ({len(grouped)})')}" + (f"   credit limit {limit}" if limit else ""))
    if not grouped:
        print("  none")
        return
    rows = [["Code", "Subject", "Type", "Credits", "Finalized"]]
    total_cr = 0.0
    for g in grouped.values():
        total_cr += g["credits"]
        cr_s = f"{int(g['credits']) if g['credits'].is_integer() else g['credits']}" if g["credits"] else "–"
        rows.append([g["code"], g["name"], "+".join(g["types"]) or "–", cr_s, g["date"] or "–"])
    print("\n".join("  " + ln for ln in grid(rows)))
    if total_cr:
        tot_s = f"{int(total_cr) if total_cr.is_integer() else total_cr}"
        print(f"  Total credits: {tot_s}" + (f" / {limit}" if limit else ""))


# --- lms & assignments -------------------------------------------------------


def _dedup_lms_subjects(subjs: list[dict[str, Any]]) -> list[dict[str, Any]]:
    grouped: dict[tuple[str, str], dict[str, Any]] = {}
    for s in subjs:
        name = _pick(s, "SubName", "sub_Fulltname", "SubjectName", "ClassNBR")
        code = _pick(s, "SubCode", "sub_shortname")
        g = grouped.setdefault(
            (code, name),
            {"code": code, "name": name, "types": [], "credits": 0.0, "faculty": [], "emails": [], "sub_ids": [], "pairs": []},
        )
        lt = _pick(s, "LectType", "lec_type")
        if lt and lt not in g["types"]:
            g["types"].append(lt)
        try:
            cr = float(_pick(s, "sub_credit", default="0"))
            g["credits"] = max(g["credits"], cr)
        except ValueError:
            pass
        fac = _full_name(s, ("EmpFirstName", "EmpMiddleName", "EmpLastName"))
        if fac and fac not in g["faculty"]:
            g["faculty"].append(fac)
        em = _pick(s, "EmpEmail")
        if em and em not in g["emails"]:
            g["emails"].append(em)
        sid = _pick(s, "SubId", "subid", "subjectId")
        eid = _pick(s, "EmpId", "empid", "EmpCode")
        if sid and sid not in g["sub_ids"]:
            g["sub_ids"].append(sid)
        if sid and (eid, sid) not in g["pairs"]:
            g["pairs"].append((eid, sid))
    return list(grouped.values())


def _lms_classes_and_courses(me: dict[str, Any]) -> tuple[list[dict[str, Any]], dict[str, list[dict[str, Any]]]]:
    cls = post(
        me,
        LMS,
        {"From": "App", "action": "getClasses", "client": me["client"], "branch_id": me["br_id"], "year": me["year"] or "", "curyear": me["year"] or "", "admno": me["admno"]},
    )
    cls_list = cls if isinstance(cls, list) else []
    cids = [str(c.get("id") or c.get("class_id")) for c in cls_list if c.get("id") or c.get("class_id")]
    raw_by_cid: dict[str, Any] = {}
    with ThreadPoolExecutor(6) as pool:
        resps = list(
            pool.map(
                lambda cid: post(
                    me,
                    LMS,
                    {"From": "App", "action": "getClassesLists", "client": me["client"], "class": cid, "year": me["year"] or "", "curyear": me["year"] or "", "admnum": me["admno"]},
                    allow_empty=True,
                ),
                cids,
            )
        )
        for cid, r in zip(cids, resps):
            raw_by_cid[cid] = r
    return cls_list, {cid: _dedup_lms_subjects((r or {}).get("Subjects") or []) for cid, r in raw_by_cid.items() if isinstance(r, dict)}


def cmd_lms(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    cls_list, by_cid = _lms_classes_and_courses(me)
    filt = getattr(a, "subject", None) or ""
    if not filt:
        if _is_json(a):
            return dump({"classes": cls_list, "courses": by_cid})
        for c in cls_list:
            cid = str(c.get("id") or c.get("class_id") or "")
            print(paint("1", c.get("class", cid)))
            courses = by_cid.get(cid) or []
            if not courses:
                print("  no subjects")
                continue
            rows = [["Code / Subject", "Type", "Cr", "Faculty"]]
            for g in courses:
                cr = f"{g['credits']:g}" if g["credits"] else "–"
                rows.append([f"{g['code']} {g['name']}".strip(), "+".join(g["types"]) or "–", cr, ", ".join(g["faculty"]) or "–"])
            print("\n".join("  " + ln for ln in grid(rows)))
        print(paint("2", "\nRun `icems lms <subject>` for syllabus, materials, and assignments."))
        return

    matched = [(c, g) for c in cls_list for g in by_cid.get(str(c.get("id") or c.get("class_id") or ""), []) if match_query(filt, g["code"], g["name"])]
    if not matched:
        raise Err(f"no LMS course matching {filt!r}")

    mat_reqs = [(g, eid, sid) for _, g in matched for eid, sid in g["pairs"]]
    asn_reqs = [(g, sid) for _, g in matched for sid in g["sub_ids"]]
    materials_by_sid: dict[str, list[dict[str, Any]]] = {}
    assigns_by_sid: dict[str, list[dict[str, Any]]] = {}
    with ThreadPoolExecutor(8) as pool:
        f_mats = [
            pool.submit(
                post,
                me,
                LMS,
                {"From": "App", "action": "studyMaterail", "client": me["client"], "empid": eid, "subjectId": sid, "curyear": me["year"] or ""},
                allow_empty=True,
            )
            for _, eid, sid in mat_reqs
        ]
        f_asns = [
            pool.submit(
                post,
                me,
                LMS,
                {"client": me["client"], "From": "App", "action": "lmsAssignments", "year": me["year"] or "", "admno": me["admno"], "subid": sid},
                allow_empty=True,
            )
            for _, sid in asn_reqs
        ]
        for (g, _, sid), f in zip(mat_reqs, f_mats):
            try:
                res = f.result()
            except Err:
                res = None
            rows = res if isinstance(res, list) else ((res or {}).get("material") or (res or {}).get("data") or [] if isinstance(res, dict) else [])
            materials_by_sid.setdefault(sid, []).extend(rows)
        for (g, sid), f in zip(asn_reqs, f_asns):
            try:
                res = f.result()
            except Err:
                res = None
            rows = res if isinstance(res, list) else ((res or {}).get("data") or (res or {}).get("assignments") or [] if isinstance(res, dict) else [])
            assigns_by_sid.setdefault(sid, []).extend(rows)

    if _is_json(a):
        return dump({"matched": matched, "materials": materials_by_sid, "assignments": assigns_by_sid})

    for _, g in matched:
        print(paint("1", f"{g['code']} {g['name']}".strip()))
        _kv(
            [
                ("Type / Credits", f"{'+'.join(g['types']) or '–'} · {g['credits']:g} cr" if g["credits"] else "+".join(g["types"])),
                ("Faculty", ", ".join(g["faculty"])),
                ("Email", ", ".join(g["emails"])),
            ]
        )
        mats: list[dict[str, Any]] = []
        seen_m: set[str] = set()
        for sid in g["sub_ids"]:
            for m in materials_by_sid.get(sid, []):
                if not isinstance(m, dict):
                    continue
                k = json.dumps([m.get("topic"), m.get("title"), m.get("ref_book"), m.get("material_url"), m.get("file_name")], sort_keys=True)
                if k not in seen_m:
                    seen_m.add(k)
                    mats.append(m)
        if mats:
            print(f"\n  {paint('1', f'Study materials ({len(mats)})')}")
            for m in mats:
                title = _pick(m, "topic", "title", "unit_name", "name", "description") or _pick(m, "ref_book")
                url = _pick(m, "material_url", "file_url", "url", "link", "file_path", "document_url")
                book = _pick(m, "ref_book", "book_name")
                line = title or url or "item"
                if book and book != title:
                    line += f"  [{book}]"
                if url:
                    line += f"  {url}"
                print(f"    {line}")
        asns = [x for sid in g["sub_ids"] for x in assigns_by_sid.get(sid, []) if isinstance(x, dict)]
        if asns:
            print(f"\n  {paint('1', f'Assignments ({len(asns)})')}")
            for x in asns:
                due = _pick(x, "due_date", "last_date", "submission_date")
                print(f"    {_pick(x, 'title', 'assignment_name', 'topic', default='Assignment')}" + (f"  due {due}" if due else ""))
        if not mats and not asns:
            print("  No study materials or assignments uploaded.")


def cmd_assignments(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    with ThreadPoolExecutor(8) as pool:
        f_sub = pool.submit(
            post,
            me,
            ASSIGN,
            {"FROM": "App", "action": "get_submitdata", "branch_id": me["br_id"], "client": me["client"], "adnonum": me["admno"], "academicyear": me["year"]},
            True,
            True,
        )
        f_lms = pool.submit(_lms_classes_and_courses, me)
        try:
            sub_data = f_sub.result()
        except Err:
            sub_data = []
        _, by_cid = f_lms.result()
        unique_subs = [(g["code"], g["name"], sid) for cid in by_cid for g in by_cid[cid] for sid in g["sub_ids"]]
        asn_results = list(
            pool.map(
                lambda t: post(
                    me,
                    LMS,
                    {"client": me["client"], "From": "App", "action": "lmsAssignments", "year": me["year"], "admno": me["admno"], "subid": t[2]},
                    allow_empty=True,
                ),
                unique_subs,
            )
        )
    if _is_json(a):
        return dump({"submitted": sub_data, "lms_assignments": [{"code": t[0], "name": t[1], "items": r} for t, r in zip(unique_subs, asn_results) if r]})

    shown = 0
    for (code, name, _), r in zip(unique_subs, asn_results):
        items = r if isinstance(r, list) else ((r or {}).get("data") or (r or {}).get("assignments") or [] if isinstance(r, dict) else [])
        for x in items:
            if not isinstance(x, dict):
                continue
            shown += 1
            due = _pick(x, "due_date", "last_date", "submission_date", default="–")
            st = _pick(x, "status", "submit_status", default="pending")
            print(f"  {code:<10} {due:<12} {st:<10} {_pick(x, 'title', 'assignment_name', 'topic', default=name)}")
    sub_rows = sub_data if isinstance(sub_data, list) else ((sub_data or {}).get("data") or (sub_data or {}).get("result") or [] if isinstance(sub_data, dict) else [])
    for x in sub_rows:
        if not isinstance(x, dict):
            continue
        shown += 1
        print(f"  {_pick(x, 'sub_code', 'subject_code', default='–'):<10} {_pick(x, 'submit_date', 'last_date', default='–'):<12} submitted  {_pick(x, 'title', 'assignment_name', 'subject_name')}")
    if not shown:
        print(f"no assignments posted for {me['year']}")


# --- fees, neft, undertaking & receipts --------------------------------------


_MOD_LABEL = {"1": "Academic", "2": "Hostel", "3": "Transport"}


def _receipt_sort_key(rc: dict[str, Any]) -> str:
    raw = _pick(rc, "paid_date", "trans_date", "receipt_date", "erp_entry_date", "date")
    for fmt in ("%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y"):
        try:
            return datetime.strptime(raw[:10], fmt).strftime("%Y-%m-%d")
        except ValueError:
            continue
    return raw


def _fetch_all_fees_and_receipts(me: dict[str, Any]) -> tuple[dict[str, Any], list[dict[str, Any]], dict[str, Any], dict[str, Any]]:
    base_p = {
        "client": me["client"],
        "br_id": me["br_id"],
        "admnum": me["admno"],
        "user_id": me["admno"],
        "from": "app",
        "hostel_current_active_academic_year": me["year"],
        "year": me["year"],
    }
    fee = post(me, FEES, {"method": "getAllFeesDatas", **base_p}, form=True) or {}
    years = sorted({str(x.get("value")) for x in (fee.get("fees_list") or []) if x.get("value")} | {str(me["year"])}, reverse=True)
    combos = [(yr, mod_id) for yr in years for mod_id in ("1", "2", "3")]

    with ThreadPoolExecutor(8) as pool:
        f_rcpts = [
            pool.submit(post, me, FEES, {"method": "getAllReceipts", **base_p, "acad_year": yr, "module_id": mod_id, "page": "1", "reciept_type": "1"}, True, True)
            for yr, mod_id in combos
        ]
        f_neft = pool.submit(post, me, NEFT, {"client": me["client"], "from": "app", "method": "get_data", "admno": me["admno"]}, False, True)
        f_und = pool.submit(post, me, UNDERTAKING, {"client": me["client"], "from": "app", "method": "getData", "admno": me["admno"], "br_id": me["br_id"]}, False, True)

        receipts: list[dict[str, Any]] = []
        seen_id: set[str] = set()
        for (yr, mod_id), f in zip(combos, f_rcpts):
            try:
                res = f.result() or {}
            except Err:
                continue
            for item in (res.get("finalReceiptArray") or []) if isinstance(res, dict) else []:
                if not isinstance(item, dict):
                    continue
                rid = str(item.get("transid") or item.get("trans_id") or "")
                key = f"{mod_id}:{rid}:{item.get('rec_no', '')}"
                if key not in seen_id:
                    seen_id.add(key)
                    receipts.append({"_module_id": mod_id, "_query_year": yr, **item})
        try:
            neft = f_neft.result() or {}
        except Err:
            neft = {}
        try:
            und = f_und.result() or {}
        except Err:
            und = {}
    receipts.sort(key=_receipt_sort_key, reverse=True)
    return fee, receipts, neft, und


def _show_receipt_detail(me: dict[str, Any], receipts: list[dict[str, Any]], query: str, as_json: bool) -> None:
    ql = query.strip().lower()
    cand = [
        r
        for r in receipts
        if ql in str(r.get("transid") or "").lower()
        or ql in str(r.get("trans_id") or "").lower()
        or ql in str(r.get("rec_no") or r.get("receipt_no") or r.get("receiptNo") or "").lower()
    ]
    if not cand:
        raise Err(f"no receipt matching {query!r}")
    rc = cand[0]
    cid_l = me["client"].lower()
    mod_id = str(rc.get("moduleId") or rc.get("module_id") or rc.get("_module_id") or "1")
    if str(rc.get("moduleparam") or "").lower() == "misc":
        ep = RECEIPT_MISC
    elif cid_l in ("gu", "gustudent", "gustudentapp"):
        ep = RECEIPT_GU.get(mod_id, RECEIPT_LEDGER)
    elif cid_l == "mrei":
        ep = RECEIPT_MREI.get(mod_id, RECEIPT_LEDGER)
    else:
        ep = RECEIPT_LEDGER
    payload = {
        "client": me["client"],
        "br_id": me["br_id"],
        "admnum": me["admno"],
        "user_id": me["admno"],
        "from": "app",
        "hostel_current_active_academic_year": me["year"],
        "year": me["year"],
        "trans_no": str(rc.get("trans_id") or ""),
        "academicyear": str(rc.get("acadYear") or rc.get("_query_year") or me["year"]),
        "collectiongrp": "",
        "receiptId": str(rc.get("transid") or ""),
    }
    html = call_raw(me["base"] + ep, payload, me["tok"], ep, form=True, timeout=me["timeout"], retries=me["retries"])
    if not html_text(html) and ep != RECEIPT_LEDGER:
        html = call_raw(me["base"] + RECEIPT_LEDGER, payload, me["tok"], RECEIPT_LEDGER, form=True, timeout=me["timeout"], retries=me["retries"])
    if as_json:
        return dump({"receipt": rc, "html": html})
    print(paint("1", f"Receipt {rc.get('rec_no') or rc.get('transid') or query}"))
    for ln in html_text(html):
        print(f"  {ln}")


def cmd_fees(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    fee, receipts, neft, und = _fetch_all_fees_and_receipts(me)
    tokens = list(getattr(a, "target", None) or [])
    if tokens:
        rid = tokens[1] if len(tokens) > 1 and tokens[0].lower() == "receipt" else tokens[0]
        return _show_receipt_detail(me, receipts, rid, _is_json(a))

    if _is_json(a):
        return dump({"fees": fee, "receipts": receipts, "neft": neft, "undertaking": und})

    tbl = fee.get("tblDta") or {}
    out_amt = float(tbl.get("total_out_amt") or 0)
    if out_amt <= 0:
        print(f"{paint('1', 'Dues')}: {paint('32', '₹0')} (no pending dues)")
    else:
        print(f"{paint('1', 'Total pending dues')}: {paint('31', money(out_amt))}")
        buckets = (
            ("Academic", "academic_outstanding"),
            ("Academic Misc", "academic_misc_outstanding"),
            ("Hostel", "hostel_outstanding"),
            ("Hostel Misc", "hostel_misc_outstanding"),
            ("Transport", "transport_outstanding"),
            ("Transport Misc", "transport_misc_outstanding"),
        )
        for label, k in buckets:
            if float(tbl.get(k) or 0) > 0:
                print(f"  {label:<16} {money(tbl.get(k))}")
        if fl := [x for x in (fee.get("fees_list") or []) if float(x.get("BalAmount") or 0) > 0]:
            rows = [["Year", "Module", "Head", "Balance"]] + [
                [str(x.get("value", "")), str(x.get("mod", "")).strip(), str(x.get("headName", "")), money(x.get("BalAmount"))] for x in fl
            ]
            print("\n".join("  " + ln for ln in grid(rows)))

    if isinstance(und, dict) and und:
        u_stat = _pick(und, "undertaking_status", "status", "message", "msg")
        pend = "pending fee" if und.get("is_fee_pending") else "clear"
        print(f"{paint('1', 'Undertaking')}: {u_stat or pend}")

    if receipts:
        total_paid = 0.0
        rows = [["Receipt", "Date", "Module", "Year", "Amount", "Mode"]]
        for rc in receipts:
            amt_raw = rc.get("amount") or rc.get("paid_amt") or rc.get("total_amount") or 0
            try:
                total_paid += float(str(amt_raw).replace(",", ""))
            except ValueError:
                pass
            mod_name = _MOD_LABEL.get(str(rc.get("moduleId") or rc.get("_module_id") or ""), str(rc.get("module_name") or ""))
            rows.append(
                [
                    _pick(rc, "rec_no", "receipt_no", "receiptNo", "transid"),
                    _pick(rc, "paid_date", "trans_date", "receipt_date", "date")[:10] or "–",
                    mod_name,
                    _pick(rc, "acadYear", "_query_year"),
                    money(amt_raw),
                    _pick(rc, "mode", "pay_mode", "payment_mode", default="–"),
                ]
            )
        print(f"\n{paint('1', f'Paid receipts ({len(receipts)})')}   total {money(total_paid)}")
        print("\n".join("  " + ln for ln in grid(rows)))
        print(paint("2", "\nRun `icems fees <receipt_no>` to inspect an itemized receipt."))

    neft_rows = neft.get("neft_data") if isinstance(neft, dict) else neft
    if isinstance(neft_rows, list) and neft_rows:
        rows = [["Date", "Type", "Amount", "Trans No", "Reconciled"]]
        for x in neft_rows:
            if isinstance(x, dict):
                rows.append(
                    [
                        _pick(x, "submitDate", "date")[:10],
                        _pick(x, "type_of_loan", "fee_type", default="–"),
                        money(x.get("amount")),
                        _pick(x, "trans_no", "utr_no", "transaction_no", default="–"),
                        _pick(x, "reconc", "status", default="–"),
                    ]
                )
        print(f"\n{paint('1', f'NEFT submissions ({len(rows) - 1})')}")
        print("\n".join("  " + ln for ln in grid(rows)))


# --- calendar & notifications ------------------------------------------------


def cmd_calendar(a: Any) -> None:
    me = context(a)
    need(me, "br_id", "admno", "year")
    lo, hi = _year_bounds(str(me["year"]))
    with ThreadPoolExecutor(3) as pool:
        f_hol = pool.submit(api_post, me, "calendar/getholiday", {"br_id": me["br_id"], "fromdate": lo, "todate": hi, "lastmodifiedby": me["email"]})
        f_evt = pool.submit(api_post, me, "calendar/getevent", {"br_id": me["br_id"], "fromdate": lo, "todate": hi, "lastmodifiedby": me["email"]})
        f_lms = pool.submit(post, me, LMS, {"client": me["client"], "From": "App", "action": "lmsCalendarData", "curyear": me["year"], "brid": me["br_id"], "admno": me["admno"]}, False, True)
        hol_r, evt_r = f_hol.result(), f_evt.result()
        try:
            lms_r = f_lms.result() or {}
        except Err:
            lms_r = {}
    if _is_json(a):
        return dump({"holidays": hol_r, "events": evt_r, "academic": lms_r})

    holidays: set[tuple[str, str]] = set()
    for x in api_rows(hol_r) + (lms_r.get("holidays") or []):
        if isinstance(x, dict):
            d = _pick(x, "date", "holiday_date", "from_date")[:10]
            name = _pick(x, "description", "holiday_name", "title", "name")
            if d and name:
                holidays.add((d, name))

    events: set[tuple[str, str]] = set()
    for x in api_rows(evt_r) + (lms_r.get("events") or []):
        if isinstance(x, dict):
            d = _pick(x, "date", "event_date", "start_date")[:10]
            name = _pick(x, "description", "event_name", "title", "name")
            if d and name:
                events.add((d, name))

    acad: set[tuple[str, str]] = set()
    for x in lms_r.get("calendarData") or []:
        if not isinstance(x, dict):
            continue
        d = _pick(x, "date", "cal_date", "start_date", "from_date")[:10]
        lbl = _pick(x, "calDesc", "description", "title", "name", "type", "dayType")
        if d and lbl and lbl.lower() not in ("instructional day", "working day"):
            acad.add((d, lbl))

    acad -= holidays | events
    printed = False
    for title, items in (("Holidays", holidays), ("Events", events), ("Academic schedule", acad)):
        if not items:
            continue
        printed = True
        print(paint("1", title))
        for span, lbl in collapse_spans(sorted(items)):
            print(f"  {span:<22} {lbl}")
        print()
    if not printed:
        print(f"no holidays or events {lo}..{hi}")


def cmd_notifications(a: Any) -> None:
    me = context(a)
    need(me, "admno")
    cid = getattr(a, "id", None)
    if cid:
        r = post(me, CIRCULAR_DETAIL, {"client": me["client"], "from": "app", "action": "getCircularData", "admnum": me["admno"], "id": str(cid)})
        if _is_json(a):
            return dump(r)
        data = r.get("getCircularData") if isinstance(r, dict) and isinstance(r.get("getCircularData"), dict) else (r if isinstance(r, dict) else {})
        title = _pick(data, "circularTitle", "title", "subject") or f"Circular {cid}"
        print(paint("1", title))
        _kv([("Date", _pick(data, "circularDate", "date")), ("From", _pick(data, "senderName", "sender", "department"))])
        for ln in html_text(_pick(data, "template", "description", "body", "message")):
            print(f"  {ln}")
        if doc := _pick(data, "documentUrl", "doc_url", "attachment"):
            print(f"\n  Attachment: {doc}")
        return

    today = date.today()
    lo, hi = (today - timedelta(days=180)).isoformat(), today.isoformat()
    with ThreadPoolExecutor(2) as pool:
        f_notif = pool.submit(api_post, me, "notifications/user/get", {})
        f_circ = pool.submit(
            post,
            me,
            CIRCULAR,
            {"client": me["client"], "from": "app", "action": "studCircularList", "admnum": me["admno"], "from_date": lo, "to_date": hi, "length": "-1"},
            False,
            True,
        )
        nr = f_notif.result()
        try:
            cr = f_circ.result() or {}
        except Err:
            cr = {}
    if _is_json(a):
        return dump({"notifications": nr, "circulars": cr})

    notifs = api_rows(nr)
    circs = cr.get("data") or cr.get("circulars") or (cr if isinstance(cr, list) else []) if isinstance(cr, dict) else (cr if isinstance(cr, list) else [])
    if not notifs and not circs:
        return print("no notifications or circulars")
    if notifs:
        print(paint("1", f"Notifications ({len(notifs)})"))
        for x in notifs:
            if isinstance(x, dict):
                dt = str(x.get("created_at") or x.get("date") or "")[:16]
                msg = _pick(x, "title", "subject", "message", "description")
                print(f"  {dt:<17} {msg}")
    if circs:
        if notifs:
            print()
        print(paint("1", f"Circulars ({len(circs)})"))
        rows = [["ID", "Date", "Title", "From"]]
        for x in circs:
            if isinstance(x, list) and len(x) >= 5:
                cid_s = str(x[8] if len(x) > 8 and x[8] is not None else x[0])
                title_s = html.unescape(" ".join(str(x[3]).split()))
                sender_s = html.unescape(" ".join(str(x[1]).split()))
                sender_s = "–" if sender_s in ("", "()") else sender_s
                rows.append([cid_s, str(x[4])[:16], title_s, sender_s])
            elif isinstance(x, dict):
                rows.append(
                    [
                        _pick(x, "circular_id", "id"),
                        _pick(x, "circular_date", "date")[:16],
                        html.unescape(_pick(x, "title", "subject")),
                        html.unescape(_pick(x, "sender", "from")) or "–",
                    ]
                )
        print("\n".join("  " + ln for ln in grid(rows)))
        print(paint("2", "\nRun `icems notifications <id>` to read a circular."))


# --- student services --------------------------------------------------------


def cmd_feedback(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    base = {"client": me["client"], "from": "app", "branch_id": me["br_id"], "admnum": me["admno"]}
    with ThreadPoolExecutor(3) as pool:
        f_cls = pool.submit(post, me, SURVEY_CLS, {**base, "method": "getclasses", "academicYear": me["year"] or ""}, False, True)
        f_surv = pool.submit(post, me, SURVEY_Q, {**base, "method": "getQuestionListData"}, False, True)
        cls = f_cls.result() or []
        cid = str(me["class_id"] or (cls[0].get("id") if cls and isinstance(cls[0], dict) else ""))
        f_turns = pool.submit(post, me, FEEDBACK_SAVE, {**base, "action": "getTurnDetail", "classid": cid, "year": me["year"] or ""}, False, True)
        f_ce = pool.submit(post, me, FEEDBACK_EXIT, {**base, "method": "default", "classid": cid, "year": me["year"] or "", "feedback_turn": "", "feedback_level": "0"}, False, True)
        turns = f_turns.result() or []
        tp_list = [t["tp"] for t in (turns if isinstance(turns, list) else []) if t.get("tp")]
        forms_res = list(pool.map(lambda tp: post(me, FEEDBACK_SAVE, {**base, "action": "index", "classid": cid, "year": me["year"] or "", "turn": tp}, False, True), tp_list))
        forms = dict(zip(tp_list, forms_res))
        ce, surv = f_ce.result(), f_surv.result()
    if _is_json(a):
        return dump({"classes": cls, "turns": turns, "forms": forms, "course_exit": ce, "survey": surv})

    for c in cls if isinstance(cls, list) else []:
        if isinstance(c, dict):
            print(f"{paint('1', str(c.get('classes', '')))} ({c.get('sem_disp_name', '')})")
    if not turns:
        print("  Class feedback: none")
    for t in (turns if isinstance(turns, list) else []):
        tp = t.get("tp", "")
        f = forms.get(tp) or {}
        state = "submitted" if f.get("feedback_submitted") else ("open" if f.get("status") == 1 else f.get("message") or "closed")
        print(f"  {t.get('turn_name', f'Turn {tp}')}: {state} · {len(f.get('Subjects') or [])} subjects · {len(f.get('THQuestion') or [])} questions")
        for s in f.get("Subjects") or []:
            fac = _full_name(s, ("EmpFirstName", "EmpMiddleName", "EmpLastName"))
            print(f"    [{s.get('LectType', '')}] {s.get('SubName', '')} — {fac}")
    if isinstance(ce, dict) and ce.get("msg"):
        print(f"  Course exit: {ce['msg']}")
    if isinstance(surv, dict):
        open_s = "open" if surv.get("studentFeedback") else "closed"
        print(f"  Survey: {open_s} ({len(surv.get('questions') or [])} questions)")


def cmd_mentorship(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    with ThreadPoolExecutor(2) as pool:
        f_yrs = pool.submit(post, me, MENTOR_YR, {"client": me["client"], "from": "app", "action": "index", "admnum": me["admno"], "br_id": me["br_id"]})
        f_proc = pool.submit(
            post,
            me,
            MENTOR,
            {"class": me["class_id"] or "", "br_id": me["br_id"], "admnum": me["admno"], "client": me["client"], "from": "app", "action": "get_proctors_details", "acad_yr": me["year"], "student_id": me["admno"]},
        )
        yrs, proc = f_yrs.result(), f_proc.result()
    if _is_json(a):
        return dump({"years": yrs, "proctor": proc})

    proctors = (proc or {}).get("proctors_list") or []
    meetings = (proc or {}).get("GetMeetingData") or []
    if not proctors:
        print("no proctor assigned")
    else:
        print(paint("1", "Mentor"))
        for p in proctors:
            name = _full_name(p, ("firstname", "middlename", "lastname"), ("name",))
            print(f"  {name:<26} {p.get('phone', ''):<14} {p.get('email', '')}")
    print(f"\nMeetings recorded: {len(meetings)}")
    if meetings:
        rows = [["Date", "Agenda / Remarks", "Status"]]
        for m in meetings:
            if isinstance(m, dict):
                rows.append([_pick(m, "meeting_date", "date")[:10], _pick(m, "agenda", "remarks", "title", "reason", default="–"), _pick(m, "status", default="–")])
        print("\n".join("  " + ln for ln in grid(rows)))


def cmd_grievance(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    r = post(me, GRIEVANCE, {"client": me["client"], "from": "app", "method": "grievancelist", "br_id": me["br_id"], "admno": me["admno"], "page": "1"}, allow_empty=True) or {}
    if _is_json(a):
        return dump(r)
    rows_raw = r.get("grievancelist") or []
    if not rows_raw:
        return print("no grievances")
    rows = [["ID", "Date", "Status", "Subject"]]
    for x in rows_raw:
        if isinstance(x, dict):
            rows.append([_pick(x, "id", "grievance_id"), _pick(x, "created_at", "date")[:10], _pick(x, "status", default="–"), _pick(x, "subject", "title", "category")])
    print("\n".join(grid(rows)))


def cmd_requests(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    with ThreadPoolExecutor(3) as pool:
        f_roles = pool.submit(post, me, REQ, {"admnum": me["admno"], "branch_id": me["br_id"], "client": me["client"], "current_acad_yr": me["year"], "from": "app", "action": "getrolewiseiddata"})
        f_svcs = pool.submit(post, me, REQ, {"client": me["client"], "from": "app", "branch_id": me["br_id"], "action": "getService", "admnum": me["admno"], "acadYr": me["year"]})
        f_couns = pool.submit(
            post,
            me,
            REQ,
            {"client": me["client"], "from": "app", "action": "getCounsellingRequestList", "admnum": me["admno"], "current_acad_yr": me["year"], "ut": "st", "length": "-1", "pageno": "1", "filterType": "", "FilterVal": "", "itemsPerPage": "5000"},
        )
        roles, svcs, couns = f_roles.result(), f_svcs.result(), f_couns.result()
    if _is_json(a):
        return dump({"roles": roles, "services": svcs, "counselling": couns})

    enabled = list(dict.fromkeys(k for item in (roles or {}).get("accessRole") or [] for k, v in item.items() if isinstance(v, dict) and str(v.get("access")) == "1"))
    print(f"{paint('1', 'Request types')}: {', '.join(enabled) or 'none'}")
    svc_rows = svcs if isinstance(svcs, list) else ((svcs or {}).get("data") if isinstance(svcs, dict) else []) or []
    print(f"{paint('1', 'Service requests')}: {len(svc_rows)}")
    for s in svc_rows:
        if isinstance(s, dict):
            print(f"  {_pick(s, 'id', 'req_id', default='–')}  {_pick(s, 'status', default='–')}  {_pick(s, 'service_name', 'title', 'subject')}")
    c_rows = (couns or {}).get("data") or []
    print(f"{paint('1', 'Counselling requests')}: {len(c_rows)}")
    for c in c_rows:
        if isinstance(c, dict):
            print(f"  {_pick(c, 'id', 'req_id', default='–')}  {_pick(c, 'date', default='–')}  {_pick(c, 'status', default='–')}  {_pick(c, 'reason', 'remarks', 'subject')}")


def cmd_exams(a: Any) -> None:
    me = context(a)
    need(me, "br_id", "year")
    r = main_post(me, "loadExamList", **{"from": "app", "class": me["class_id"] or "", "year": me["year"], "br_id": me["br_id"]})
    if _is_json(a):
        return dump(r)
    exams = (r or {}).get("other_info") or (r or {}).get("data") or []
    if not exams:
        return print((r or {}).get("msg") or "no online exams")
    rows = [["Exam", "Subject", "Date", "Status"]]
    for ex in exams:
        if isinstance(ex, dict):
            rows.append([_pick(ex, "exam_name", "title"), _pick(ex, "subject_name", "sub_name", default="–"), _pick(ex, "exam_date", "date", default="–"), _pick(ex, "status", default="–")])
    print("\n".join(grid(rows)))


def cmd_placement(a: Any) -> None:
    me = context(a)
    need(me, "admno")
    r = post(me, PLACE, {"client_name": me["client"], "from": "app", "action": "getJobList", "sector_id": "", "admnum": me["admno"], "pageno": "1", "itemsPerPage": "100"}, allow_empty=True) or {}
    if _is_json(a):
        return dump(r)
    jobs = r.get("jobData") or []
    if not jobs:
        return print("no placement jobs")
    rows = [["Company", "Role", "CTC", "Deadline", "Status"]]
    for j in jobs:
        if isinstance(j, dict):
            rows.append(
                [
                    _pick(j, "company_name"),
                    _pick(j, "job_title", "designation"),
                    _pick(j, "ctc", "package", default="–"),
                    _pick(j, "last_date", "apply_last_date", default="–")[:10],
                    _pick(j, "status", "applied_status", default="open"),
                ]
            )
    print("\n".join(grid(rows)))


def cmd_certificates(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    det = post(me, CERT, {"client": me["client"], "from": "app", "branch_id": me["br_id"], "action": "get_student_details", "admnum": me["admno"], "acadYr": me["year"], "login_type": "st", "data_from": "admno"}) or {}
    app_id = _pick(det, "applicationno")
    reg_no = _pick(det, "registration_no", "reg_no") or str(me.get("rollno") or "")
    existing = _pick(det, "existingStudent", default="1")

    with ThreadPoolExecutor(2) as pool:
        f_avail = pool.submit(
            post,
            me,
            CERT,
            {"client": me["client"], "from": "app", "branch_id": me["br_id"], "action": "viewCertificates", "admnum": me["admno"], "acadYr": me["year"], "login_type": "st", "user_type": "st", "data_from": "admno", "application_id": app_id, "existingStudent": existing, "callFrom": "app"},
            False,
            True,
        )
        f_applied = pool.submit(
            post,
            me,
            CERT,
            {"client": me["client"], "from": "app", "branch_id": me["br_id"], "action": "viewAppliedCertificates", "admnum": me["admno"], "acadYr": me["year"], "application_id": app_id, "registration_no": reg_no},
            False,
            True,
        )
        try:
            avail = f_avail.result() or {}
        except Err:
            avail = {}
        try:
            applied = f_applied.result() or {}
        except Err:
            applied = {}
    if _is_json(a):
        return dump({"details": det, "available": avail, "applied": applied})

    print(paint("1", f"{det.get('name', me['admno'])} · {det.get('classes', '')} {det.get('sem_disp_name', '')}".strip()))
    _kv([("Application No", app_id), ("APAAR ID", _pick(det, "ApaarId") or "unset")])
    avail_rows = (avail.get("data") if isinstance(avail, dict) else avail) or []
    app_rows = (applied.get("data") if isinstance(applied, dict) else applied) or []
    if avail_rows:
        print(f"\n{paint('1', f'Available certificates ({len(avail_rows)})')}")
        for c in avail_rows:
            if isinstance(c, dict):
                print(f"  {_pick(c, 'certificate_name', 'cert_name', 'title', 'name')}")
    if app_rows:
        print(f"\n{paint('1', f'Applied requests ({len(app_rows)})')}")
        for c in app_rows:
            if isinstance(c, dict):
                print(f"  {_pick(c, 'ack_no', 'id', default='–')}  {_pick(c, 'status', default='–')}  {_pick(c, 'certificate_name', 'cert_name', 'title')}")


def cmd_medical_leave(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id")
    r = post(me, MED_LEAVE, {"client": me["client"], "from": "app", "action": "index", "br_id": me["br_id"], "admnum": me["admno"]})
    if _is_json(a):
        return dump(r)
    print(r.get("message") or f"eligibility: {r.get('eligibility')}")
    leaves = r.get("leave_list") or r.get("data") or []
    for lv in leaves if isinstance(leaves, list) else []:
        if isinstance(lv, dict):
            print(f"  {_pick(lv, 'from_date', 'from')}..{_pick(lv, 'to_date', 'to')}  {_pick(lv, 'status', default='–')}  {_pick(lv, 'reason', 'remarks')}")


def cmd_digilocker(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year")
    r = post(me, NAD, {"client": me["client"], "from": "app", "branch_id": me["br_id"], "method": "flagAbcid", "admnum": me["admno"], "acadYr": me["year"]})
    if _is_json(a):
        return dump(r)
    if isinstance(r, dict):
        flag = r.get("flag") if "flag" in r else r.get("status")
        state = "linked" if flag in (True, 1, "1", "true", "True") else "not linked"
        abc_id = _pick(r, "abc_id", "abcid", "ApaarId")
        msg = _pick(r, "msg", "message")
        print(f"ABC / DigiLocker: {state}" + (f" ({abc_id})" if abc_id else "") + (f" — {msg}" if msg else ""))
    else:
        print(f"ABC / DigiLocker: {'linked' if r else 'not linked'}")


def cmd_performance(a: Any) -> None:
    me = context(a)
    need(me, "admno", "br_id", "year", "class_id")
    d_today = date.today()
    mon = d_today - timedelta(days=d_today.weekday())
    with ThreadPoolExecutor(4) as pool:
        f_att = pool.submit(
            post,
            me,
            ATT,
            {"from": "app", "admno": me["admno"], "client": me["client"], "branch_id": me["br_id"], "year": me["year"], "method": "GetCourseWiseReport", "curyear": me["year"], "classid": me["class_id"]},
        )
        f_fee = pool.submit(_fetch_all_fees_and_receipts, me)
        f_tt = pool.submit(_fetch_timetable, me, mon)
        f_seat = pool.submit(_fetch_seating, me)
        att = f_att.result()
        fee, receipts, _, _ = f_fee.result()
        tt = f_tt.result()
        try:
            seating = f_seat.result()
        except Err:
            seating = []
    if _is_json(a):
        return dump({"attendance": att, "fees": fee, "receipts": receipts, "timetable": tt, "seating": seating})

    target_pct = _target()
    end = att.get("endrow") or {}
    pre, tot = int(end.get("AttdPre", 0) or 0), int(end.get("AttdAll", 0) or 0)
    pct = end.get("AttdPerc", round(pre / tot * 100, 2) if tot else 0)
    low = [x for x in _group_attendance(att) if x["avg"] < target_pct]
    print(f"{paint('1', 'Attendance')}: {pre}/{tot} = {pct}%" + (f"  ({paint('31', f'{len(low)} below {target_pct:g}%')})" if low else f"  ({paint('32', 'all on track')})"))

    out_amt = float((fee.get("tblDta") or {}).get("total_out_amt") or 0)
    paid = sum(float(str(rc.get("amount") or rc.get("paid_amt") or 0).replace(",", "") or 0) for rc in receipts)
    print(f"{paint('1', 'Fees')}: {money(out_amt)} pending · {money(paid)} paid ({len(receipts)} receipts)")

    today_name = DAYS[d_today.weekday()]
    slots = sorted((tt.get("emp_timetable") or {}).get(today_name) or [], key=slot_from)
    upcoming = [x for x in seating if str(x.get("exam_date") or "")[:10] >= d_today.isoformat()]
    if slots:
        print(f"\n{paint('1', 'Today')}: {len(slots)} periods ({slot_from(slots[0])}–{slot_to(slots[-1])})")
    elif upcoming:
        nx = upcoming[0]
        label, rel = when(date.fromisoformat(nx["exam_date"]))
        print(f"\n{paint('1', 'Next exam')}: {label} ({rel}) · {nx['exam_time'][:5]} · {nx['subject_name']} · room {nx['room_no']} seat {nx['seat_no']}")
    else:
        print(f"\n{paint('1', 'Today')}: no regular classes")

    print(f"\n{paint('1', 'Results')}")
    cmd_results(SimpleNamespace(target=[], json=False))
