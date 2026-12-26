#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Fails if a Rust library in the desktop or iOS build has no license that suits an App Store app.

Looks at the licenses the crates declare. Libraries of the operating system are not covered.
The iOS app has no crate yet, so its list is the one the whole workspace would have on iOS.
"""

import json
import re
import subprocess
import sys

TARGETS = ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "aarch64-apple-ios", "aarch64-linux-android"]
ALLOWED = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0", "ISC", "MIT", "MPL-2.0", "Unicode-3.0",
    "Unlicense", "Zlib",
}


def allowed(expression):
    """Evaluates an SPDX expression. Older crates write "MIT/Apache-2.0" for OR."""
    tokens = re.findall(r"[()]|[^\s()]+", (expression or "").replace("/", " OR "))
    words = []
    skip = False
    for token in tokens:
        if skip:  # the name of an exception, which only adds permissions
            skip = False
        elif token == "WITH":
            skip = True
        elif token in ("(", ")"):
            words.append(token)
        elif token in ("AND", "OR"):
            words.append(token.lower())
        else:
            words.append(str(token in ALLOWED))
    # Only brackets, "and", "or", "True" and "False" are left.
    return bool(words) and eval(" ".join(words))


def main():
    failed = False
    for target in TARGETS:
        command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
        data = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)
        packages = {p["id"]: p for p in data["packages"]}
        nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
        used, todo = set(), list(data["workspace_members"])
        while todo:
            package = todo.pop()
            if package not in used:
                used.add(package)
                deps = nodes[package]["deps"]
                todo += [d["pkg"] for d in deps if any(k["kind"] != "dev" for k in d["dep_kinds"])]
        bad = sorted(f'{packages[p]["name"]}: {packages[p]["license"]}' for p in used if not allowed(packages[p]["license"]))
        print(f"{target}: {len(used)} crates, {len(bad)} not allowed")
        for line in bad:
            print("  " + line)
        failed |= bool(bad)
    sys.exit(failed)


if __name__ == "__main__":
    main()
