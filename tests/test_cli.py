from __future__ import annotations

import pytest

from icems import cli, commands


def _me():
    return {
        "account": "default",
        "timeout": 10,
        "retries": 0,
        "tok": "tok",
        "client": "GUSTUDENTAPP",
        "base": "https://gustudentapp.icloudems.com/",
        "admno": "A1",
        "br_id": "11",
        "year": "2026-2027",
        "class_id": "cls-3",
        "rollno": "2500001",
        "email": "user@example.com",
        "sem": "3",
        "profile": {"result": {"division": "Section-A", "firstname": "Alex", "lastname": "Student"}},
        "claims": {"exp": 1999999999},
        "session": {"tt_branchwise": True},
    }


def test_bare_help_and_minimal_flags(capsys):
    cli.main([])
    out = capsys.readouterr().out
    assert "usage: icems <command> [args]" in out
    assert "attendance [DATE]" in out
    assert "--account" not in out
    assert "--summary" not in out

    ap = cli.build_parser()
    for removed in ("--account", "--year", "--class-id", "--timeout", "--retries", "--refresh", "--raw", "-s", "--summary", "--day", "--target", "--pdf", "--receipts", "--circulars"):
        with pytest.raises(SystemExit):
            ap.parse_args(["attendance", removed])

    args = ap.parse_args(["results", "save", "sem1", "--json"])
    assert args.command == "results"
    assert args.target == ["save", "sem1"]
    assert args.json is True

    with pytest.raises(SystemExit):
        ap.parse_args(["login", "a@b.com", "--json"])


def test_login_prompts_tty_and_accepts_positional_otp(monkeypatch, capsys):
    calls = []

    def fake_login(contact, otp, account="default", **kwargs):
        calls.append((contact, otp, account))
        return "otp sent" if not otp else "logged in"

    monkeypatch.setattr(commands, "login", fake_login)
    monkeypatch.setattr(commands, "context", lambda *a, **kw: _me())
    monkeypatch.setattr(commands.sys.stdin, "isatty", lambda: True)
    monkeypatch.setattr("builtins.input", lambda prompt: "654321")

    cli.main(["login", "user@example.com"])
    out = capsys.readouterr().out
    assert "OTP sent to user@example.com" in out
    assert "logged in as Alex Student (A1)" in out
    assert calls == [("user@example.com", None, "default"), ("user@example.com", "654321", "default")]


def test_attendance_default_and_daywise_cl_extra_skip_empty(monkeypatch, capsys):
    me = _me()
    monkeypatch.setattr(commands, "context", lambda *a, **kw: me)
    monkeypatch.setenv("ICEMS_TARGET", "75")

    def fake_post(m, path, payload, form=False, allow_empty=False):
        if payload.get("method") == "GetDailyReport":
            return {
                "AttendanceArray": {
                    "2026-10-16": {
                        "08:30 TO 09:20": {"subjectId": "CS101", "lec_type": "PP", "status": "CL", "isPresent": True},
                        "09:20 TO 10:10": {"subjectId": "CS102", "lec_type": "PR", "status": "E", "isPresent": True},
                        "10:10 TO 11:00": {"subjectId": "CS103", "lec_type": "PP", "status": "A", "isPresent": False},
                        "11:00 TO 11:50": {"subjectId": "", "lec_type": "", "status": ""},
                    }
                }
            }
        if payload.get("method") == "GetCourseWiseReport":
            return {
                "from_date": "2026-08-01",
                "to_date": "2026-12-18",
                "endrow": {"AttdPre": 30, "AttdAll": 40, "AttdPerc": 75.0},
                "table": {"0": {"sub_code": "CS101", "subname": "COA", "lec_type": "PP", "AttdPre": 30, "AttdAll": 40}},
            }
        raise AssertionError(payload)

    monkeypatch.setattr(commands, "post", fake_post)
    cli.main(["attendance", "2026-10-16"])
    out_day = capsys.readouterr().out
    assert "2 present · 1 absent" in out_day
    assert "other" not in out_day
    assert "✓ CL" in out_day
    assert "✓ E" in out_day
    assert "11:00–11:50" not in out_day

    cli.main(["attendance"])
    out_sum = capsys.readouterr().out
    assert "Overall  30/40 classes = 75.0%" in out_sum
    assert "On track (1)" in out_sum
    assert "2 present · 1 absent" in out_sum


def test_timetable_empty_week_explains_holidays_and_seating(monkeypatch, capsys):
    me = _me()
    monkeypatch.setattr(commands, "context", lambda *a, **kw: me)

    def fake_post(m, path, payload, form=False, allow_empty=False):
        if path in (commands.TT_BRANCH, commands.TT_BATCH):
            return {"emp_timetable": {}}
        if path == commands.LMS and payload.get("action") == "lmsCalendarData":
            return {"calendarData": [{"cal_date": "2026-12-14", "calDesc": "Non Instructional Day"}, {"cal_date": "2026-12-15", "calDesc": "Non Instructional Day"}]}
        if path == commands.SEAT:
            act = payload.get("action")
            if act == "getMyExamSession":
                return {"examSessionArray": [{"sessionNameStore": "Fall 2026-27"}]}
            if act == "getMyExam":
                return {"myExamArray": [{"exam_name": "ETE"}]}
            if act == "getMyExamDate":
                return {"myExamDateArray": [{"exam_date": "2026-12-16"}]}
            if act == "stud_seating_plan":
                return {"arrange": [{"exam_date": "2026-12-16", "exam_time": "09:30:00", "exam_to_time": "12:30:00", "subject_name": "COA", "sub_code": "CS201", "room_no": "B-101", "seat_no": "12", "exam_name": "ETE"}]}
        raise AssertionError((path, payload))

    monkeypatch.setattr(commands, "post", fake_post)
    monkeypatch.setattr(commands, "api_post", lambda *a, **kw: {"data": []})
    cli.main(["timetable", "2026-12-16"])
    out = capsys.readouterr().out
    assert "no regular classes" in out
    assert "2026-12-14..2026-12-15  Non Instructional Day" in out
    assert "COA" in out and "room B-101" in out


def test_results_cold_start_fallback_and_save_pdf(tmp_path, monkeypatch, capsys):
    me = _me()
    saved_sessions = []
    monkeypatch.setattr(commands, "context", lambda *a, **kw: me)
    monkeypatch.setattr(commands, "save_session", lambda s, acc: saved_sessions.append((s, acc)))

    def fake_post(m, path, payload, form=False, allow_empty=False):
        if path == commands.ENROLL and payload.get("method") == "student_data":
            return {"class": "Btech Sem III", "prev_details": [{"classid": "cls-2", "div": "Section-A", "academic_year": "", "class": "Btech Sem II"}]}
        if path == commands.FORM:
            return {"subex": []}
        if path == commands.REPORT_CARD:
            if payload.get("semesterNumeric[]") == "2":
                return {"isResultPublish": True, "tempDataArray": [{"x": 1}], "marksheet_type": "1", "sub_exam_typeAA": "ses-2p", "class_id": "cls-2", "acad_year": "2025-2026"}
            return {"isResultPublish": False, "tempDataArray": []}
        if path == commands.RES:
            act = payload.get("action")
            if act == "allExamSession":
                return {"getMyExamSession": [{"idsubexam": "ses-2", "subexamname": "Winter 2025-26"}]}
            if act in ("getClass", "getDivision", "getMyExam"):
                return {"getMyClass": [], "getMyDevision": [], "datalist": []}
            if act == "searchNow" and payload.get("class_id") == "cls-2" and payload.get("exam_id") == "134":
                return [{"subject_code": "CS102", "subject_name": "DSA - PP", "exams": [{"components": [{"component": "Mid Term Examination", "marks_display": "19.00/20"}]}]}]
            return []
        raise AssertionError((path, payload))

    monkeypatch.setattr(commands, "post", fake_post)
    monkeypatch.setattr(commands, "call_bytes", lambda *a, **kw: b"\r\n %PDF-1.4\nmarksheet")

    cli.main(["results"])
    out = capsys.readouterr().out
    assert "Sem II · 2026-2027 · Winter 2025-26" in out
    assert "19/20" in out
    assert "Official report card PDFs available: Sem 2" in out
    assert saved_sessions and "v2:2026-2027" in saved_sessions[-1][0]["plans"]

    pdf_out = tmp_path / "sem2.pdf"
    cli.main(["results", "save", "sem2", str(pdf_out)])
    assert pdf_out.read_bytes() == b"%PDF-1.4\nmarksheet"
    assert f"saved {pdf_out}" in capsys.readouterr().out


def test_admit_card_status_and_save_pdf(tmp_path, monkeypatch, capsys):
    me = _me()
    monkeypatch.setattr(commands, "context", lambda *a, **kw: me)

    def fake_post(m, path, payload, form=False, allow_empty=False):
        mth = payload.get("method")
        if mth == "showSemester":
            return {"sessionNameStore": [{"sessionNameStore": "Fall 2026-2027"}]}
        if mth == "showClasses":
            return {"selectedClassNameArray": [{"class_id": "cls-3", "sem_disp_name": "Sem III"}]}
        if mth == "showSession":
            return {"examNameArray": [{"id": "ETE==", "componentName": "ETE "}]}
        if mth == "SubmitForm":
            return {
                "finalClassListArray": [
                    {
                        "class_id": "cls-3",
                        "acad_year": "2026-2027",
                        "admitCardForExamType": "2",
                        "admitCardForExamType_sessionNameStore": "Fall 2026-2027",
                        "subexamtype_admitcard": ["ETE=="],
                    }
                ]
            }
        raise AssertionError((path, payload))

    monkeypatch.setattr(commands, "post", fake_post)
    monkeypatch.setattr(commands, "call_bytes", lambda *a, **kw: b"  \r\n\n%PDF-1.4\nbody")

    cli.main(["admit-card"])
    assert "ready  ETE  (Fall 2026-2027)" in capsys.readouterr().out

    pdf_out = tmp_path / "admit.pdf"
    cli.main(["admit-card", "save", str(pdf_out)])
    assert pdf_out.read_bytes() == b"%PDF-1.4\nbody"
    assert f"saved {pdf_out}" in capsys.readouterr().out


def test_enrollment_fees_receipt_and_notifications(monkeypatch, capsys):
    me = _me()
    monkeypatch.setattr(commands, "context", lambda *a, **kw: me)
    seen_payloads = []

    def fake_post(m, path, payload, form=False, allow_empty=False):
        seen_payloads.append((path, payload))
        if path == commands.ENROLL:
            if payload.get("method") == "student_data":
                return {"fullname": "Alex Student", "admissionno": "A1", "class": "Sem III", "classid": "cls-3", "my_classcredit_limit": "25"}
            if payload.get("method") == "get_slip_data":
                assert payload.get("admno") == "A1"
                return {
                    "courselist": [
                        {"sub_code": "CS201", "sub_name": "COA", "lec_type": "PP", "sub_credit": "4.00", "FinalizedDate": "2026-07-28"},
                        {"sub_code": "CS201", "sub_name": "COA", "lec_type": "PR", "sub_credit": "0.00", "FinalizedDate": "2026-07-28"},
                    ]
                }
            return {}
        if path == commands.FEES:
            if payload.get("method") == "getAllFeesDatas":
                return {"tblDta": {"total_out_amt": 0}, "fees_list": []}
            if payload.get("module_id") == "1":
                return {"finalReceiptArray": [{"transid": "99", "trans_id": "99", "rec_no": "R-99", "paid_date": "01/08/2026", "amount": "50000", "mode": "UPI", "acadYear": "2026-2027", "moduleId": "1"}]}
            return {"finalReceiptArray": []}
        if path == commands.NEFT:
            return {"neft_data": [{"submitDate": "2026-07-15", "type_of_loan": "Self", "amount": "50000", "trans_no": "UTR123", "reconc": "Yes"}]}
        if path == commands.UNDERTAKING:
            return {"is_fee_pending": 0, "status": "signed"}
        if path == commands.CIRCULAR:
            assert payload.get("admnum") == "A1"
            return {"data": [[1, "()", "Alex", "Winter &amp; Break", "2026-12-10", None, 0, "", "901", "1"]]}
        if path == commands.CIRCULAR_DETAIL:
            return {"circularTitle": "Winter Break", "circularDate": "2026-12-10", "template": "<p>Campus closed Dec 25</p>", "documentUrl": "https://icloudems.com/c.pdf"}
        raise AssertionError((path, payload))

    monkeypatch.setattr(commands, "post", fake_post)
    monkeypatch.setattr(commands, "api_post", lambda *a, **kw: {"data": []})
    monkeypatch.setattr(commands, "call_raw", lambda url, *a, **kw: "<div><h2>FEE RECEIPT</h2><p>Paid ₹50,000</p></div>")

    cli.main(["enrollment"])
    out_enr = capsys.readouterr().out
    assert "CS201" in out_enr and "COA" in out_enr and "PP+PR" in out_enr and "Total credits: 4 / 25" in out_enr

    cli.main(["fees"])
    out_fee = capsys.readouterr().out
    assert "no pending dues" in out_fee
    assert "R-99" in out_fee and "01/08/2026" in out_fee
    assert "UTR123" in out_fee and "Yes" in out_fee

    cli.main(["fees", "R-99"])
    out_rc = capsys.readouterr().out
    assert "FEE RECEIPT" in out_rc and "Paid ₹50,000" in out_rc

    cli.main(["notifications"])
    out_notif = capsys.readouterr().out
    assert "901" in out_notif and "Winter & Break" in out_notif and "()" not in out_notif

    cli.main(["notifications", "901"])
    out_det = capsys.readouterr().out
    assert "Campus closed Dec 25" in out_det and "https://icloudems.com/c.pdf" in out_det


def test_lms_deduplication_subject_materials_mentorship_certificates(monkeypatch, capsys):
    me = _me()
    monkeypatch.setattr(commands, "context", lambda *a, **kw: me)

    def fake_post(m, path, payload, form=False, allow_empty=False):
        if path == commands.LMS:
            act = payload.get("action")
            if act == "getClasses":
                return [{"id": "cls-3", "class": "Sem III"}]
            if act == "getClassesLists":
                return {
                    "Subjects": [
                        {"SubCode": "CS201", "SubName": "Computer Organization and Architecture", "LectType": "PP", "sub_credit": "4.00", "SubId": "7", "EmpId": "E1", "EmpFirstName": "Prof", "EmpLastName": "A", "EmpEmail": "a@example.com"},
                        {"SubCode": "CS201", "SubName": "Computer Organization and Architecture", "LectType": "PR", "sub_credit": "0.00", "SubId": "7", "EmpId": "E2", "EmpFirstName": "Prof", "EmpLastName": "B", "EmpEmail": "b@example.com"},
                    ]
                }
            if act == "studyMaterail":
                return [{"topic": "Unit 1", "material_url": "https://drive.google.com/u1"}]
            if act == "lmsAssignments":
                return [{"title": "Cache Design", "due_date": "2026-11-10"}]
        if path == commands.MENTOR_YR:
            return {"year": [{"acadyear": "2026-2027"}]}
        if path == commands.MENTOR:
            return {"proctors_list": [{"firstname": "R.", "lastname": "Sharma", "phone": "9999", "email": "r@example.com"}], "GetMeetingData": [{"meeting_date": "2026-09-10", "agenda": "Intro", "status": "done"}]}
        if path == commands.CERT:
            if payload.get("action") == "get_student_details":
                return {"name": "Alex", "applicationno": "APP1", "ApaarId": ""}
            if payload.get("action") == "viewAppliedCertificates":
                raise commands.Err("SQL syntax error")
            return {"data": [{"certificate_name": "Bonafide"}]}
        raise AssertionError((path, payload))

    monkeypatch.setattr(commands, "post", fake_post)

    cli.main(["lms"])
    out_lms = capsys.readouterr().out
    assert out_lms.count("CS201") == 1
    assert "PP+PR" in out_lms and "Prof A, Prof B" in out_lms

    cli.main(["lms", "COA"])
    out_mat = capsys.readouterr().out
    assert "Unit 1" in out_mat and "https://drive.google.com/u1" in out_mat
    assert "Cache Design" in out_mat

    cli.main(["mentorship"])
    out_ment = capsys.readouterr().out
    assert "R. Sharma" in out_ment and "Intro" in out_ment and "{'meeting_date'" not in out_ment

    cli.main(["certificates"])
    out_cert = capsys.readouterr().out
    assert "Bonafide" in out_cert
