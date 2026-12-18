"""Pure formatting, math, and parsing helpers for icems."""

from __future__ import annotations

import calendar
import json
import os
import re
import sys
from datetime import date, timedelta
from html.parser import HTMLParser
from typing import Any

COMP_ORDER = ("IA", "IA 2", "Mid Term Examination", "LAB", "LAB Test", "Course Based Project", "Practical ETE", "ETE")
COMP_SHORT = {"Mid Term Examination": "MTE", "Practical ETE": "Practical"}


class _TextParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.skip = False
        self.out: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag in ("style", "script"):
            self.skip = True

    def handle_endtag(self, tag: str) -> None:
        if tag in ("style", "script"):
            self.skip = False
        elif tag in ("div", "tr", "p", "li", "br", "h1", "h2", "h3", "h4"):
            self.out.append("\n")

    def handle_data(self, data: str) -> None:
        if not self.skip:
            t = " ".join(data.split())
            if t:
                self.out.append(t + " ")


def html_text(raw: str) -> list[str]:
    """Extract non-empty readable lines from an HTML document."""
    p = _TextParser()
    p.feed(raw)
    return [ln.strip() for ln in "".join(p.out).splitlines() if ln.strip()]


def dump(obj: Any) -> None:
    print(json.dumps(obj, indent=1, ensure_ascii=False))


def paint(code: str, s: str) -> str:
    return f"\033[{code}m{s}\033[0m" if sys.stdout.isatty() and "NO_COLOR" not in os.environ else s


def bar(pct: float, width: int = 10) -> str:
    n = round(min(max(pct, 0.0), 100.0) / 100.0 * width)
    return "█" * n + "░" * (width - n)


def grid(rows: list[list[str]]) -> list[str]:
    """Align columns: first left-justified, remaining right-justified."""
    if not rows:
        return []
    w = [max(len(c) for c in col) for col in zip(*rows)]
    return ["  ".join(c.ljust(n) if i == 0 else c.rjust(n) for i, (c, n) in enumerate(zip(r, w))) for r in rows]


def when(d: date, today: date | None = None) -> tuple[str, str]:
    """Format date into ('Tue 3 Nov', 'tomorrow')."""
    ref = today or date.today()
    n = (d - ref).days
    rel = {0: "today", 1: "tomorrow", -1: "yesterday"}.get(n) or (f"in {n} days" if n > 0 else f"{-n} days ago")
    return f"{d:%a} {d.day} {d:%b}", rel


def mins(t: str) -> int:
    return int(t[:2]) * 60 + int(t[3:5])


def month_bounds(d: date | None = None) -> tuple[str, str]:
    d = d or date.today()
    last = calendar.monthrange(d.year, d.month)[1]
    return d.replace(day=1).isoformat(), d.replace(day=last).isoformat()


def gap(parts: list[tuple[int, int]], target: float) -> int:
    """Return classes to attend in each part (>0) or miss in each part (<=0) to meet target fraction."""
    active = [(a, d) for a, d in parts if d]
    if not active:
        return 0
    mean = lambda n: sum((a + max(n, 0)) / (d + abs(n)) for a, d in active) / len(active)
    n = 0
    if mean(0) < target:
        while mean(n := n + 1) < target:
            pass
        return n
    while mean(-(n + 1)) >= target:
        n += 1
    return -n


def slot_from(e: dict[str, Any]) -> str:
    return str(e.get("fromTime") or e.get("fromtime") or "")


def slot_to(e: dict[str, Any]) -> str:
    return str(e.get("toTime") or e.get("totime") or "")


def slot_date(e: dict[str, Any]) -> str:
    return str(e.get("fromDate") or e.get("date") or "")


def slot_title(e: dict[str, Any]) -> str:
    """Extract course name, falling back on substituted slots where subject_full omits it."""
    kind = e.get("lectType") or e.get("LectType") or ""
    full = e.get("subject_full") or ""
    parsed = full.split(" - ", 1)[-1].split(f" ({kind})")[0].strip() if " - " in full else ""
    return parsed or e.get("SubName") or e.get("sub_Fulltname") or e.get("sub_Code") or ""


def slot_teacher(e: dict[str, Any]) -> str:
    if e.get("empFName"):
        return str(e["empFName"])
    if e.get("EmpFirstName_alt"):
        alt = " ".join(x for x in (e.get("EmpFirstName_alt"), e.get("EmpMiddleName_alt"), e.get("EmpLastName_alt")) if x)
        return f"{alt} (sub)"
    return " ".join(x for x in (e.get("EmpFirstName"), e.get("EmpMiddleName"), e.get("EmpLastName")) if x)


def format_results_summary(found: list[dict[str, Any]], year: str = "") -> str:
    """Render one aligned table per semester; re-sits fill in missing marks from first sitting."""
    marks = lambda s: re.sub(r"\.0+(?=/|$)", "", s) if s[:1].isdigit() else s.split("/")[0].replace("-", "–")
    sems: dict[tuple[str, str], dict[str, Any]] = {}
    for b in found:
        sem_yr = str(b.get("year") or year or "")
        sem = sems.setdefault((sem_yr, b["class"]), {"year": sem_yr, "class": b["class"], "sessions": [], "subjects": {}})
        if b["session"] not in sem["sessions"]:
            sem["sessions"].append(b["session"])
        for r in b["rows"]:
            name = re.sub(r" - PP$", "", r["subject_name"]).replace(" - PR", " (PR)")
            cells = sem["subjects"].setdefault(r["subject_code"], {"name": name, "cells": {}})["cells"]
            for e in r["exams"]:
                for k in e["components"]:
                    got = cells.setdefault(k["component"], [])
                    if (b["session"], k["marks_display"]) not in got:
                        got.append((b["session"], k["marks_display"]))

    blocks = []
    for (_, cls), sem in sorted(sems.items()):
        comps = sorted(
            {c for s in sem["subjects"].values() for c in s["cells"]},
            key=lambda c: COMP_ORDER.index(c) if c in COMP_ORDER else len(COMP_ORDER),
        )
        rows = [["Subject"] + [COMP_SHORT.get(c, c) for c in comps]]
        notes = []
        for s in sem["subjects"].values():
            row = [s["name"]]
            for c in comps:
                got = s["cells"].get(c)
                if not got:
                    row.append("–")
                    continue
                best = next((g for g in got if g[1][:1].isdigit()), got[0])
                star = best[0] != got[0][0] and best[1] != got[0][1]
                row.append(marks(best[1]) + ("*" if star else ""))
                if star:
                    notes.append(f"* {s['name']} {COMP_SHORT.get(c, c)}: {marks(best[1])} in {best[0]} (first sitting: {marks(got[0][1])})")
            rows.append(row)
        if any(c == "******" for r in rows[1:] for c in r[1:]):
            notes.append("****** = result pending")
        if any("DB" in r for r in rows[1:]):
            notes.append("DB = debarred in that sitting")
        head = " · ".join(p for p in (cls, sem["year"], " + ".join(sem["sessions"])) if p)
        blocks.append(f"\n{paint('1', head)}\n" + "\n".join(grid(rows) + notes))
    return "\n".join(blocks).lstrip("\n")


def api_rows(r: Any) -> list[Any]:
    d = r.get("data") if isinstance(r, dict) else r
    if isinstance(d, dict):
        return d.get("result") or d.get("data") or []
    return d if isinstance(d, list) else []


def parse_day(spec: str | None, today: date | None = None) -> date:
    """Resolve '', 'today', 'yesterday', 'tomorrow', 'next', 'prev', or YYYY-MM-DD."""
    ref = today or date.today()
    s = (spec or "").strip().lower()
    if not s or s == "today":
        return ref
    if s == "yesterday":
        return ref - timedelta(days=1)
    if s == "tomorrow":
        return ref + timedelta(days=1)
    if s == "next":
        return ref + timedelta(days=7)
    if s == "prev":
        return ref - timedelta(days=7)
    return date.fromisoformat(s)


def money(val: Any) -> str:
    """Format an INR amount without trailing '.00' noise."""
    if val in (None, ""):
        return "₹0"
    try:
        n = float(str(val).replace(",", ""))
    except ValueError:
        return f"₹{val}"
    return f"₹{int(n):,}" if n.is_integer() else f"₹{n:,.2f}"


def match_query(query: str, *texts: str) -> bool:
    """Match substring case-insensitively, by initials, or Sem N <-> Roman."""
    q = query.strip().lower()
    if not q:
        return True
    roman_map = {"1": "i", "2": "ii", "3": "iii", "4": "iv", "5": "v", "6": "vi", "7": "vii", "8": "viii"}
    rev_map = {v: k for k, v in roman_map.items()}
    sem_variants: set[str] = set()
    if q_sem := re.match(r"^sem(?:ester)?\s*([1-8])$", q):
        r = roman_map[q_sem.group(1)]
        sem_variants = {f"sem {r}", f"sem{r}", f"sem {q_sem.group(1)}", f"sem{q_sem.group(1)}"}
    elif (q_rom := re.match(r"^sem(?:ester)?\s*([ivx]+)$", q)) and (n := rev_map.get(q_rom.group(1))):
        sem_variants = {f"sem {n}", f"sem{n}", f"sem {q_rom.group(1)}", f"sem{q_rom.group(1)}"}
    for t in texts:
        low = t.lower()
        if sem_variants:
            if any(re.search(rf"(?<![a-z0-9]){re.escape(v)}(?![a-z0-9])", low) for v in sem_variants):
                return True
            continue
        if q in low:
            return True
        words = [w for w in re.split(r"[^a-z0-9]+", low) if w]
        ini = "".join(w[0] for w in words)
        ini_major = "".join(w[0] for w in words if w not in {"and", "of", "the", "in", "for", "to", "a"})
        if q == ini or q == ini_major or (len(q) >= 2 and (ini.startswith(q) or ini_major.startswith(q))):
            return True
    return False


def collapse_spans(items: list[tuple[str, str]]) -> list[tuple[str, str]]:
    """Collapse consecutive ISO dates sharing the same label into 'YYYY-MM-DD..DD' spans."""
    if not items:
        return []
    out: list[tuple[str, str]] = []
    start_d = end_d = items[0][0]
    cur_label = items[0][1]
    for d_s, label in items[1:]:
        try:
            step = (date.fromisoformat(d_s) - date.fromisoformat(end_d)).days == 1
        except ValueError:
            step = False
        if label == cur_label and step:
            end_d = d_s
        else:
            out.append((start_d if start_d == end_d else f"{start_d}..{end_d}", cur_label))
            start_d = end_d = d_s
            cur_label = label
    out.append((start_d if start_d == end_d else f"{start_d}..{end_d}", cur_label))
    return out
