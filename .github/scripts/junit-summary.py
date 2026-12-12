#!/usr/bin/env python3
"""Turn the JUnit XML reports in reports/ into the job summary and annotations.

Standard library only. Prints nothing and succeeds when there is no report: the tests decide
whether the job fails, this only reports them.
"""
import os
import pathlib
import xml.etree.ElementTree as ET

reports = sorted(pathlib.Path("reports").rglob("*.xml"))
total = failed = skipped = 0
failures = []
for report in reports:
    try:
        root = ET.parse(report).getroot()
    except ET.ParseError as err:
        print(f"::warning file={report}::not a JUnit report: {err}")
        continue
    for case in root.iter("testcase"):
        total += 1
        problem = case.find("failure")
        if problem is None:
            problem = case.find("error")
        if problem is not None:
            failed += 1
            name = f"{case.get('classname', '')}::{case.get('name', '')}".strip(":")
            message = (problem.get("message") or problem.text or "failed").strip().splitlines()
            first = message[0] if message else "failed"
            failures.append((name, first, case.get("file"), case.get("line")))
        elif case.find("skipped") is not None:
            skipped += 1

for name, message, path, line in failures[:50]:
    where = f"file={path}" + (f",line={line}" if line else "") + "," if path else ""
    print(f"::error {where}title={name}::{message}")

summary = os.environ.get("GITHUB_STEP_SUMMARY")
if summary and reports:
    with open(summary, "a", encoding="utf-8") as out:
        icon = "❌" if failed else "✅"
        out.write(f"### {icon} Tests: {total - failed - skipped} passed, {failed} failed, {skipped} skipped\n\n")
        if failures:
            out.write("| Test | Message |\n| --- | --- |\n")
            for name, message, _, _ in failures[:50]:
                cell = message.replace("|", "\\|")
                out.write(f"| `{name}` | {cell} |\n")
            if len(failures) > 50:
                out.write(f"\n…and {len(failures) - 50} more.\n")
