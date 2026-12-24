#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Fails if the release bot would forget the version of a crate.

It raises the versions in Cargo.lock only for the crates in release-please-config.json. With one missing there, the
next release cannot be built.
"""

import json
import re
import subprocess
import sys


def main():
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps"]
    crates = {p["name"] for p in json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)["packages"]}
    with open("release-please-config.json", encoding="utf-8") as file:
        entries = json.load(file)["packages"]["."]["extra-files"]
    paths = [e["jsonpath"] for e in entries if e["path"] == "Cargo.lock"]
    listed = {name for path in paths for name in re.findall(r"@\.name\.value=='([^']+)'", path)}
    for name in sorted(crates - listed):
        print(f"{name} is missing in extra-files of release-please-config.json")
    for name in sorted(listed - crates):
        print(f"{name} is in release-please-config.json, but there is no such crate")
    sys.exit(crates != listed)


if __name__ == "__main__":
    main()
