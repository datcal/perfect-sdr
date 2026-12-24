#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Fails if the release bot would forget the version of a crate.

It raises the versions in Cargo.lock only for the crates in release-please-config.json. Any other crate with the version
of the app would have an outdated one there after the next release, which then cannot be built. So only the apps have a
version; without one, Cargo uses 0.0.0.
"""

import json
import re
import subprocess
import sys


def main():
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps"]
    packages = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)["packages"]
    crates = {p["name"] for p in packages if p["version"] != "0.0.0"}
    with open("release-please-config.json", encoding="utf-8") as file:
        entries = json.load(file)["packages"]["."]["extra-files"]
    paths = [e["jsonpath"] for e in entries if e["path"] == "Cargo.lock"]
    listed = {name for path in paths for name in re.findall(r"@\.name\.value=='([^']+)'", path)}
    for name in sorted(crates - listed):
        print(f"{name}: remove the version from its Cargo.toml, only the apps have one")
    for name in sorted(listed - crates):
        print(f"{name} is in release-please-config.json, but there is no such crate with a version")
    sys.exit(crates != listed)


if __name__ == "__main__":
    main()
