#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Fails if a commit message does not follow Conventional Commits 1.0.0.

With a file name: checks the message in it, as a git hook. Otherwise reads one JSON string per line from the input.
Merge commits are exempt; the callers leave them out.
"""

import json
import re
import sys

TYPES = ["build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test"]
FIRST_LINE = re.compile(rf"({'|'.join(TYPES)})(\([^()\s]+\))?!?: \S.*")


def problem(message):
    """What is wrong with the message, or None."""
    lines = message.strip().splitlines() or [""]
    if not FIRST_LINE.fullmatch(lines[0]):
        return "does not start with a type, a colon and a space"
    if len(lines) > 1 and lines[1].strip():
        return "needs an empty line after the first line"
    return None


def main():
    if len(sys.argv) > 1:
        with open(sys.argv[1], encoding="utf-8") as file:
            text = file.read().split("\n# ------------------------ >8 ------------------------")[0]
        messages = ["\n".join(line for line in text.splitlines() if not line.startswith("#"))]
    else:
        messages = [json.loads(line) for line in sys.stdin if line.strip()]
    failed = not messages
    for message in messages:
        wrong = problem(message)
        failed |= bool(wrong)
        print(f"{'wrong' if wrong else 'ok   '}  {(message.strip().splitlines() or [''])[0]!r}")
        if wrong:
            print(f"       {wrong}")
    if failed:
        print(f"\nWrite it like this: 'fix(source): find sticks without a serial number'\nTypes: {', '.join(TYPES)}")
        print("More in CONTRIBUTING.md and at https://www.conventionalcommits.org/en/v1.0.0/")
    sys.exit(failed)


if __name__ == "__main__":
    main()
