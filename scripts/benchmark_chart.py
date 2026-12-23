"""Draws docs/benchmark.json as a light and a dark SVG and writes the table in docs/speed.md.

usage: python3 scripts/benchmark_chart.py
"""

import json
import math
import pathlib

ROOT = pathlib.Path(__file__).parent.parent
THEMES = {
    "light": {
        "surface": "#ffffff",
        "text": "#191919",
        "muted": "#666666",
        "grid": "#e6e6e6",
        "again": "#257de0",
        "first": "#f47230",
    },
    "dark": {
        "surface": "#0d1117",
        "text": "#efefef",
        "muted": "#9c9c9c",
        "grid": "#2a2f37",
        "again": "#338ced",
        "first": "#e76624",
    },
}
CASES = {"again": "Code that is already formatted", "first": "Code formatted for the first time"}
TICKS = [1, 3, 10, 30, 100, 300, 1000]
WIDTH, LEFT, RIGHT = 820, 190, 70
TOP, HEADING, ROW, BAR, GAP = 118, 32, 46, 14, 14
NOTES = [
    "Linters check different things. All use their default rules, except the three below that have none.",
    "ESLint and Stylelint use their recommended sets, and clang-tidy its bugprone checks.",
    "Clippy and golangci-lint also check types, which xfmt does not, so those are not like for like.",
    "yamllint, Stylelint and ShellCheck take most of the time where they run, and check more than xfmt.",
    "oxfmt and Prettier only format JSON. xfmt and Biome also lint it.",
    "Ruff prints one line per finding, as xfmt does. Its default output is slower.",
    "1,500 real files per language, but one project each for Rust (xfmt), C (AWS-LC) and Go (golangci-lint).",
]
START, END = "<!-- benchmark table -->", "<!-- end of benchmark table -->"


def across(times: float) -> float:
    share = math.log(times / TICKS[0]) / math.log(TICKS[-1] / TICKS[0])
    return LEFT + share * (WIDTH - LEFT - RIGHT)


def spoken(times: float) -> str:
    return f"{times:.0f}×" if times >= 10 else f"{times:.1f}×"


def duration(seconds: float) -> str:
    return f"{seconds:.1f} s" if seconds >= 1 else f"{seconds * 1000:.0f} ms"


def text(x: float, y: float, words: str, color: str, size: int = 13, extra: str = "") -> str:
    return f'<text x="{x:.1f}" y="{y:.1f}" fill="{color}" font-size="{size}" {extra}>{words}</text>'


def bar(times: float, y: float, color: str) -> str:
    """Grows right from 1x when xfmt is faster and left when it is slower."""
    base, end = across(1), across(times)
    side = 1 if end >= base else -1
    corner = min(4, abs(end - base))
    inside = BAR - 2 * corner
    return (
        f'<path fill="{color}" d="M{base:.1f} {y}H{end - side * corner:.1f}'
        f"q{side * corner:.1f} 0 {side * corner:.1f} {corner:.1f}v{inside:.1f}"
        f'q0 {corner:.1f} {-side * corner:.1f} {corner:.1f}H{base:.1f}z"/>'
    )


def ratios(language: dict) -> dict[str, dict[str, float]]:
    ours = language["tools"]["xfmt"]
    return {
        name: {case: tool[case]["median"] / ours[case]["median"] for case in CASES}
        for name, tool in language["tools"].items()
        if name != "xfmt"
    }


def chart(results: dict, theme: dict) -> str:
    rows, y = [], TOP
    for language in results["languages"].values():
        rows.append(text(20, y + 20, language["label"], theme["text"], 14, 'font-weight="600"'))
        band = f'<rect y="{y}" width="{WIDTH}" height="{HEADING - 2}" fill="{theme["surface"]}"/>'
        rows.insert(-1, band)
        y += HEADING
        for name, times in ratios(language).items():
            middle = y + BAR + 1
            rows.append(text(LEFT - 12, middle + 5, name, theme["text"], 13, 'text-anchor="end"'))
            for case, top in zip(CASES, (y, y + BAR + 2), strict=True):
                rows.append(bar(times[case], top, theme[case]))
                rows.append(text(
                    max(across(times[case]), across(1)) + 7,
                    top + 11,
                    spoken(times[case]),
                    theme["text"],
                    12,
                ))
            y += ROW
        y += GAP
    grid = []
    for tick in TICKS:
        x = across(tick)
        color = theme["muted"] if tick == 1 else theme["grid"]
        grid.append(f'<path stroke="{color}" d="M{x:.1f} {TOP}V{y}"/>')
        grid.append(text(x, y + 18, f"{tick:,}×", theme["muted"], 12, 'text-anchor="middle"'))
    legend, x = [], 20
    for case, label in CASES.items():
        legend.append(f'<rect x="{x}" y="75" width="12" height="12" rx="3" fill="{theme[case]}"/>')
        legend.append(text(x + 18, 86, label, theme["muted"]))
        x += 235
    note = f"1× is the same speed as xfmt. Log scale: each gridline is about 3 times the last. {results['machine']}."
    head = [
        text(20, 32, "How many times faster xfmt is", theme["text"], 18, 'font-weight="600"'),
        text(
            20,
            54,
            "Time to lint and format the same files, using each tool&#8217;s default rules.",
            theme["muted"],
        ),
    ]
    foot = [
        text(20, y + 44 + 18 * line, words, theme["muted"], 12)
        for line, words in enumerate([note, *NOTES])
    ]
    height = y + 60 + 18 * len(NOTES)
    font = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif"
    return "\n".join([
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {height}" width="{WIDTH}" '
        f'height="{height}" font-family="{font}" role="img" aria-label="How many times faster xfmt is">',
        f'<rect width="{WIDTH}" height="{height}" fill="{theme["surface"]}"/>',
        *head,
        *legend,
        *grid,
        *rows,
        *foot,
        "</svg>\n",
    ])


def table(results: dict) -> str:
    def cell(tool: dict, case: str, faster: float | None) -> str:
        run = tool[case]
        times = f"{duration(run['median'])} ({duration(run['low'])} to {duration(run['high'])})"
        return f"{times} | {spoken(faster) if faster else ''}"

    lines = [
        "| Language | Tool | Already formatted | xfmt is faster by | First time | xfmt is faster by |",
        "|---|---|---|---|---|---|",
    ]
    for language in results["languages"].values():
        faster = ratios(language)
        for name, tool in language["tools"].items():
            title = f"**{name}**" if name == "xfmt" else f"{tool['version']}"
            cells = " | ".join(cell(tool, case, faster.get(name, {}).get(case)) for case in CASES)
            lines.append(f"| {language['label']} | {title} | {cells} |")
    return "\n".join(lines)


def main() -> None:
    results = json.loads((ROOT / "docs/benchmark.json").read_text())
    for mode, theme in THEMES.items():
        (ROOT / f"docs/benchmark-{mode}.svg").write_text(chart(results, theme))
    page = ROOT / "docs/speed.md"
    before, rest = page.read_text().split(START)
    after = rest.split(END)[1]
    page.write_text(f"{before}{START}\n{table(results)}\n{END}{after}")


main()
