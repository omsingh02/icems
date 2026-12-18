#!/usr/bin/env python3
"""Generate monochrome SVG/PNG brand assets for icems from HTML templates and headless Chromium."""

from __future__ import annotations

import os
import pathlib
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
CHROMIUM = os.environ.get("CHROMIUM_PATH") or "/usr/bin/chromium"

INK = "#0c0e12"
SURFACE = "#13161c"
BORDER = "#242933"
PAPER = "#f4f4f5"
MUTED = "#94a3b8"
SUB_LIGHT = "#52525b"
GREEN = "#4ade80"
DIM = "#64748b"


def mark_svg(*, tile: str = "#111317", glyph: str = "#fafafa", size: int | None = None) -> str:
    dims = f' width="{size}" height="{size}"' if size else ""
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"{dims} role="img" aria-label="icems">'
        f'<rect width="64" height="64" rx="15" fill="{tile}"/>'
        f'<path d="M16 22L27 32L16 42" fill="none" stroke="{glyph}" stroke-width="4.8" stroke-linecap="round" stroke-linejoin="round"/>'
        f'<rect x="33" y="19.6" width="17" height="4.8" rx="2.4" fill="{glyph}"/>'
        f'<rect x="33" y="29.6" width="13" height="4.8" rx="2.4" fill="{glyph}"/>'
        f'<rect x="33" y="39.6" width="17" height="4.8" rx="2.4" fill="{glyph}"/>'
        f"</svg>"
    )


def html_shell(body: str, *, bg: str = INK) -> str:
    return f"""<!doctype html>
<html>
<head>
<meta charset="utf-8">
<style>
  :root {{
    --ink: {INK};
    --surface: {SURFACE};
    --border: {BORDER};
    --paper: {PAPER};
    --muted: {MUTED};
    --sub-light: {SUB_LIGHT};
    --green: {GREEN};
    --dim: {DIM};
    --sans: 'Inter Display', 'Inter', system-ui, -apple-system, sans-serif;
    --mono: 'JetBrainsMono Nerd Font', 'JetBrains Mono', ui-monospace, 'DejaVu Sans Mono', monospace;
  }}
  * {{ margin: 0; padding: 0; box-sizing: border-box; }}
  html, body {{
    width: 100%;
    height: 100%;
    overflow: hidden;
    background: {bg};
    color: var(--paper);
    font-family: var(--sans);
    -webkit-font-smoothing: antialiased;
  }}
  .mono {{ font-family: var(--mono); font-variant-ligatures: none; }}
</style>
</head>
<body>{body}</body>
</html>"""


def render_png(out: pathlib.Path, html: str, width: int, height: int, *, scale: int = 2, transparent: bool = False) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        page = pathlib.Path(tmp) / "render.html"
        page.write_text(html, encoding="utf-8")
        cmd = [
            CHROMIUM,
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--hide-scrollbars",
            f"--force-device-scale-factor={scale}",
            f"--window-size={width},{height}",
            f"--screenshot={out}",
        ]
        if transparent:
            cmd.append("--default-background-color=00000000")
        cmd.append(page.as_uri())
        subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print(f"wrote {out.relative_to(ROOT)} ({out.stat().st_size} bytes)")


def banner_html(*, dark: bool) -> str:
    fg = PAPER if dark else "#111317"
    sub = MUTED if dark else SUB_LIGHT
    mark = mark_svg(tile=PAPER, glyph="#111317", size=86) if dark else mark_svg(tile="#111317", glyph="#fafafa", size=86)
    body = f"""
    <div style="width:1200px;height:210px;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:14px">
      <div style="display:flex;align-items:center;gap:24px">
        {mark}
        <span style="font-size:74px;font-weight:700;letter-spacing:-0.04em;line-height:1;color:{fg}">icems</span>
      </div>
      <p style="font-size:21px;font-weight:450;letter-spacing:-0.01em;color:{sub}">Read-only CLI for the iCloudEMS student portal.</p>
    </div>"""
    return html_shell(body, bg="transparent")


def _att_rows() -> str:
    items = [
        ("████████░░", "83.3%", "can miss 4", "Computer Organization", "PP 25/30"),
        ("████████░░", "84.4%", "can miss 4 of each", "Java Programming", "PP 28/33 · PR 22/26"),
        ("█████████░", "85.7%", "can miss 5 of each", "Database Systems", "PP 30/35 · PR 24/28"),
        ("█████████░", "88.0%", "can miss 4 of each", "Discrete Mathematics", "PP 31/35 · PR 22/25"),
        ("█████████░", "90.0%", "can miss 5 of each", "Data Structures", "PP 27/30 · PR 27/30"),
    ]
    out = []
    for b, pct, gap_s, name, detail in items:
        out.append(
            f'<div style="white-space:pre;line-height:1.58">'
            f'<span style="color:var(--green)">  {b}  {pct}</span>'
            f'<span style="color:var(--paper)">  {gap_s:<20}{name:<24}</span>'
            f'<span style="color:var(--dim)">{detail}</span>'
            f"</div>"
        )
    return "\n".join(out)


def cli_preview_html() -> str:
    body = f"""
    <div style="width:1120px;height:574px;padding:12px;display:flex;background:transparent">
      <div style="width:100%;height:100%;background:var(--ink);border:1px solid var(--border);border-radius:12px;display:flex;flex-direction:column;overflow:hidden">
        <div style="height:36px;padding:0 18px;background:var(--surface);border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between">
          <span class="mono" style="font-size:12px;color:var(--muted)">icems — interactive session</span>
          <span class="mono" style="font-size:12px;color:var(--dim)">protocol v3.2.8 · rust</span>
        </div>

        <div class="mono" style="padding:16px 22px;border-bottom:1px solid var(--border);font-size:13px">
          <div style="margin-bottom:6px"><span style="color:var(--green);font-weight:700">$</span> <span style="color:var(--paper);font-weight:600">icems attendance</span></div>
          <div style="color:var(--paper);font-weight:600">Attendance  01/08/2026 – 18/12/2026   <span style="font-weight:400;color:var(--muted)">(target 75%)</span></div>
          <div style="margin-top:2px;margin-bottom:8px;white-space:pre"><span style="color:var(--paper)">Overall  240/280 classes = 85.71%  </span><span style="color:var(--green)">█████████████████░░░</span><span style="color:var(--paper)">  can miss 40</span></div>
          <div style="color:var(--paper);font-weight:600;margin-bottom:2px">On track (5)</div>
          {_att_rows()}
        </div>

        <div style="flex:1;display:grid;grid-template-columns:1.36fr 1fr;min-height:0">
          <div class="mono" style="padding:16px 22px;border-right:1px solid var(--border);font-size:12.5px;line-height:1.58">
            <div style="margin-bottom:6px"><span style="color:var(--green);font-weight:700">$</span> <span style="color:var(--paper);font-weight:600">icems results sem2</span></div>
            <div style="color:var(--paper);font-weight:600;margin-bottom:4px">Sem II · 2025-2026 · Winter 2025-2026</div>
            <div style="color:var(--muted);white-space:pre">Subject                     MTE    LAB  Practical      ETE</div>
            <div style="color:var(--paper);white-space:pre">OOPS Using C++            34/50  22/25          –   72/100</div>
            <div style="color:var(--paper);white-space:pre">Discrete Mathematics      38/50      –          –   68/100</div>
            <div style="color:var(--paper);white-space:pre">Probability &amp; Statistics  31/50      –          –  64/100*</div>
            <div style="color:var(--paper);white-space:pre">Applied Aptitude (PR)         –  20/25      42/50        –</div>
            <div style="color:var(--dim);margin-top:8px">* Probability &amp; Statistics ETE: 64/100 in re-sit</div>
            <div style="color:var(--muted);margin-top:2px">Report card PDFs: Sem 1, Sem 2 (icems results save)</div>
          </div>

          <div class="mono" style="padding:16px 22px;font-size:12.5px;line-height:1.58">
            <div style="margin-bottom:6px"><span style="color:var(--green);font-weight:700">$</span> <span style="color:var(--paper);font-weight:600">icems fees</span></div>
            <div style="white-space:pre"><span style="color:var(--paper);font-weight:600">Dues: </span><span style="color:var(--green);font-weight:600">₹0</span><span style="color:var(--muted)"> (no pending dues)</span></div>
            <div style="color:var(--paper);margin-bottom:8px">Undertaking: clear</div>
            <div style="color:var(--muted);white-space:pre">Receipt   Date        Module    Amount</div>
            <div style="color:var(--paper);white-space:pre">104821    14/05/2026  Hostel    ₹50,000</div>
            <div style="color:var(--paper);white-space:pre">104519    10/03/2026  Academic  ₹42,000</div>
            <div style="color:var(--paper);white-space:pre">103904    22/08/2025  Academic  ₹35,000</div>
            <div style="color:var(--dim);margin-top:10px">Run `icems fees &lt;receipt_no&gt;` for full HTML receipt</div>
          </div>
        </div>
      </div>
    </div>"""
    return html_shell(body, bg="transparent")


def social_preview_html() -> str:
    body = f"""
    <div style="width:1280px;height:640px;padding:56px 64px;background:var(--ink);display:flex;flex-direction:column;justify-content:space-between">
      <div style="display:flex;align-items:center;gap:16px">
        {mark_svg(tile=PAPER, glyph="#111317", size=48)}
        <span style="font-size:32px;font-weight:700;letter-spacing:-0.03em;color:var(--paper)">icems</span>
      </div>

      <div style="display:flex;align-items:center;justify-content:space-between;gap:48px">
        <div style="max-width:520px">
          <h1 style="font-size:56px;line-height:1.06;font-weight:700;letter-spacing:-0.035em;color:var(--paper)">Student portal, in the terminal.</h1>
          <p style="margin-top:20px;font-size:21px;line-height:1.45;color:var(--muted)">Attendance gaps, timetables, marks across sittings, fee receipts, and admit card PDFs.</p>
        </div>

        <div class="mono" style="width:576px;flex:none;background:var(--surface);border:1px solid var(--border);border-radius:10px;padding:22px 24px;font-size:13px;line-height:1.65">
          <div style="margin-bottom:10px;padding-bottom:8px;border-bottom:1px solid var(--border);color:var(--dim);display:flex;justify-content:space-between">
            <span><span style="color:var(--green);font-weight:700">$</span> <span style="color:var(--paper)">icems attendance</span></span>
            <span>target 75%</span>
          </div>
          <div style="white-space:pre"><span style="color:var(--paper);font-weight:600">Overall  240/280 = 85.71%  </span><span style="color:var(--green)">can miss 40</span></div>
          <div style="white-space:pre;margin-top:6px"><span style="color:var(--green)">████████░░ 83.3%</span>  <span style="color:var(--paper)">can miss 4   COA</span></div>
          <div style="white-space:pre"><span style="color:var(--green)">█████████░ 84.4%</span>  <span style="color:var(--paper)">can miss 4   Java</span></div>
          <div style="white-space:pre"><span style="color:var(--green)">█████████░ 90.0%</span>  <span style="color:var(--paper)">can miss 5   DSA</span></div>
          <div style="margin-top:16px;padding-top:12px;border-top:1px solid var(--border)">
            <div style="color:var(--dim);margin-bottom:4px"><span style="color:var(--green);font-weight:700">$</span> <span style="color:var(--paper)">icems results save &amp;&amp; icems admit-card save</span></div>
            <div style="color:var(--muted)">saved report-card-sem2.pdf (78 KB)</div>
            <div style="color:var(--muted)">saved admit-card-ete.pdf (124 KB)</div>
          </div>
        </div>
      </div>

      <div class="mono" style="display:flex;gap:12px;font-size:14px;color:var(--muted)">
        <span style="border:1px solid var(--border);border-radius:6px;padding:6px 12px">Rust</span>
        <span style="border:1px solid var(--border);border-radius:6px;padding:6px 12px">Single binary</span>
        <span style="border:1px solid var(--border);border-radius:6px;padding:6px 12px">Read-only · MIT</span>
      </div>
    </div>"""
    return html_shell(body, bg=INK)


def main() -> None:
    ASSETS.mkdir(parents=True, exist_ok=True)
    svg_path = ASSETS / "logo-mark.svg"
    svg_path.write_text(mark_svg(tile="#111317", glyph="#fafafa") + "\n", encoding="utf-8")
    print(f"wrote {svg_path.relative_to(ROOT)} ({svg_path.stat().st_size} bytes)")

    render_png(
        ASSETS / "logo-mark-512.png",
        html_shell(f'<div style="width:512px;height:512px;display:flex;align-items:center;justify-content:center">{mark_svg(tile="#111317", glyph="#fafafa", size=512)}</div>', bg="transparent"),
        512,
        512,
        scale=1,
        transparent=True,
    )
    render_png(ASSETS / "readme-banner-dark.png", banner_html(dark=True), 1200, 210, scale=2, transparent=True)
    render_png(ASSETS / "readme-banner-light.png", banner_html(dark=False), 1200, 210, scale=2, transparent=True)
    render_png(ASSETS / "cli-preview.png", cli_preview_html(), 1120, 574, scale=2, transparent=True)
    render_png(ASSETS / "social-preview.png", social_preview_html(), 1280, 640, scale=1, transparent=False)


if __name__ == "__main__":
    main()
