from datetime import date

from icems.render import (
    api_rows,
    collapse_spans,
    format_results_summary,
    gap,
    grid,
    html_text,
    match_query,
    money,
    parse_day,
    slot_date,
    slot_from,
    slot_teacher,
    slot_title,
    slot_to,
    when,
)


def test_gap_below_and_above_target():
    # 25/40 = 62.5%; need x such that (25+x)/(40+x) >= 0.75 -> 100+4x >= 120+3x -> x=20
    assert gap([(25, 40)], 0.75) == 20
    # 36/40 = 90%; can miss x such that 36/(40+x) >= 0.75 -> 48 >= 40+x -> x=8 -> -8
    assert gap([(36, 40)], 0.75) == -8
    # Mixed PP/PR parts
    assert gap([(33, 39), (24, 28)], 0.75) == -4
    assert gap([], 0.75) == 0


def test_when_relative_labels():
    ref = date(2026, 12, 10)
    assert when(ref, today=ref) == ("Thu 10 Dec", "today")
    assert when(date(2026, 12, 11), today=ref) == ("Fri 11 Dec", "tomorrow")
    assert when(date(2026, 12, 8), today=ref) == ("Tue 8 Dec", "2 days ago")


def test_grid_alignment():
    lines = grid([["Subject", "MTE"], ["Java", "18/20"], ["DSA", "20/20"]])
    assert lines == ["Subject    MTE", "Java     18/20", "DSA      20/20"]


def test_html_text_strips_style_and_tags():
    raw = "<style>.a{color:red}</style><div><h3>SLIP</h3><p>Name: Om</p></div>"
    assert html_text(raw) == ["SLIP", "Name: Om"]


def test_substituted_timetable_slot_fallbacks():
    sub_slot = {
        "AltChangeId": "323925",
        "date": "2026-12-08",
        "fromtime": "09:20",
        "totime": "10:10",
        "lectType": "PP",
        "SubName": "Java Programming",
        "EmpFirstName_alt": "Dr. A.",
        "EmpMiddleName_alt": "K.",
        "EmpLastName_alt": "Verma",
        "subject_full": "Btech_CSE II 2025-2026 Sem III -  (PP) CS203 Section-A (Room-101)",
    }
    assert slot_date(sub_slot) == "2026-12-08"
    assert slot_from(sub_slot) == "09:20"
    assert slot_to(sub_slot) == "10:10"
    assert slot_title(sub_slot) == "Java Programming"
    assert slot_teacher(sub_slot) == "Dr. A. K. Verma (sub)"

    normal_slot = {
        "fromDate": "2026-12-08",
        "fromTime": "08:30",
        "toTime": "09:20",
        "lectType": "PP",
        "empFName": "Verma Dr. A. K.",
        "subject_full": "Btech_CSE II 2025-2026 Sem III - COA (PP) CS201",
    }
    assert slot_title(normal_slot) == "COA"
    assert slot_teacher(normal_slot) == "Verma Dr. A. K."


def test_results_summary_resit_and_db():
    found = [
        {
            "session": "Fall 2026",
            "class": "Sem III",
            "exam": "MTE",
            "rows": [
                {
                    "subject_code": "CS101",
                    "subject_name": "Java - PP",
                    "exams": [{"components": [{"component": "Mid Term Examination", "marks_display": "DB"}]}],
                }
            ],
        },
        {
            "session": "Re-Exam",
            "class": "Sem III",
            "exam": "MTE",
            "rows": [
                {
                    "subject_code": "CS101",
                    "subject_name": "Java - PP",
                    "exams": [{"components": [{"component": "Mid Term Examination", "marks_display": "18.00/20"}]}],
                }
            ],
        },
    ]
    out = format_results_summary(found, "2026-2027")
    assert "18/20*" in out
    assert "first sitting: DB" in out


def test_api_rows_variants():
    assert api_rows({"data": {"result": [{"a": 1}]}}) == [{"a": 1}]
    assert api_rows({"data": [{"b": 2}]}) == [{"b": 2}]
    assert api_rows([{"c": 3}]) == [{"c": 3}]
    assert api_rows({}) == []


def test_results_summary_multi_year_and_pending_note():
    found = [
        {
            "year": "2025-2026",
            "session": "Winter 2025-26",
            "class": "Sem II",
            "exam": "MTE",
            "rows": [
                {"subject_code": "CS102", "subject_name": "DSA - PP", "exams": [{"components": [{"component": "Mid Term Examination", "marks_display": "19.00/20"}]}]},
            ],
        },
        {
            "year": "2026-2027",
            "session": "Fall 2026-27",
            "class": "Sem III",
            "exam": "MTE",
            "rows": [
                {"subject_code": "CS201", "subject_name": "COA - PP", "exams": [{"components": [{"component": "Mid Term Examination", "marks_display": "******"}]}]},
            ],
        },
    ]
    out = format_results_summary(found)
    assert "Sem II · 2025-2026 · Winter 2025-26" in out
    assert "Sem III · 2026-2027 · Fall 2026-27" in out
    assert "****** = result pending" in out


def test_parse_day_match_query_money_and_collapse():
    ref = date(2026, 12, 18)
    assert parse_day(None, today=ref) == ref
    assert parse_day("yesterday", today=ref) == date(2026, 12, 17)
    assert parse_day("tomorrow", today=ref) == date(2026, 12, 19)
    assert parse_day("next", today=ref) == date(2026, 12, 25)
    assert parse_day("prev", today=ref) == date(2026, 12, 11)
    assert parse_day("2026-10-16", today=ref) == date(2026, 10, 16)

    assert match_query("coa", "Computer Organization and Architecture")
    assert match_query("CS201", "CS201", "COA")
    assert match_query("sem1", "Sem I")
    assert match_query("sem2", "Sem 2")
    assert not match_query("sem1", "Sem II")
    assert not match_query("sem1", "Sem III")
    assert not match_query("os", "Database Management Systems")

    assert money(10000) == "₹10,000"
    assert money("250.50") == "₹250.50"
    assert money(0) == "₹0"

    assert collapse_spans([("2026-07-01", "ETE"), ("2026-07-02", "ETE"), ("2026-07-05", "Holiday")]) == [
        ("2026-07-01..2026-07-02", "ETE"),
        ("2026-07-05", "Holiday"),
    ]
