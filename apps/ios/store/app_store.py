#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Prepares a version in App Store Connect. It never submits anything for review: a person does that on the website.

    app_store.py prepare VERSION BUILD   waits for the uploaded build, then fills in the version, the build and the texts
    app_store.py pictures FOLDER         replaces the pictures of the version that is being prepared

The texts are in en-US beside this file. FOLDER has a folder per picture size with the pictures in the order of their names,
as build.js makes them. Set ASC_KEY, ASC_KEY_ID and ASC_ISSUER as for build.sh. Needs only Python and openssl.
"""

import base64
import hashlib
import json
import os
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ADDRESS = os.environ.get("ASC_ADDRESS", "https://api.appstoreconnect.apple.com")
BUNDLE = os.environ.get("BUNDLE") or "io.github.datcal.perfect-sdr"
LOCALE = "en-US"
TEXTS = Path(__file__).parent / LOCALE
# In these states Apple lets a version be changed. A version that is with Apple or approved is left alone.
EDITABLE = {"PREPARE_FOR_SUBMISSION", "DEVELOPER_REJECTED", "REJECTED", "METADATA_REJECTED", "INVALID_BINARY"}
RELEASED = {"READY_FOR_DISTRIBUTION", "REPLACED_WITH_NEW_VERSION"}
WAIT, PAUSE = 3600, float(os.environ.get("ASC_PAUSE", 30))


def token():
    """Apple accepts one for at most 20 minutes, so every request gets its own."""

    def part(data):
        return base64.urlsafe_b64encode(data).rstrip(b"=")

    now = int(time.time())
    header = {"alg": "ES256", "kid": os.environ["ASC_KEY_ID"], "typ": "JWT"}
    claims = {"iss": os.environ["ASC_ISSUER"], "iat": now, "exp": now + 600, "aud": "appstoreconnect-v1"}
    text = part(json.dumps(header).encode()) + b"." + part(json.dumps(claims).encode())
    command = ["openssl", "dgst", "-sha256", "-sign", os.environ["ASC_KEY"]]
    signature = subprocess.run(command, input=text, stdout=subprocess.PIPE, check=True).stdout
    # openssl writes the two numbers as DER, Apple wants them as 32 bytes each.
    numbers, at = b"", 2
    for _ in range(2):
        length = signature[at + 1]
        numbers += signature[at + 2 : at + 2 + length].lstrip(b"\0").rjust(32, b"\0")
        at += 2 + length
    return (text + b"." + part(numbers)).decode()


def call(method, path, body=None):
    url = path if path.startswith("http") else ADDRESS + path
    data = None if body is None else json.dumps({"data": body}).encode()
    for attempt in range(5):
        headers = {"Authorization": f"Bearer {token()}", "Content-Type": "application/json"}
        try:
            with urllib.request.urlopen(urllib.request.Request(url, data, headers, method=method), timeout=60) as answer:
                text = answer.read()
                return json.loads(text) if text else {}
        except urllib.error.HTTPError as error:
            # Only reading is repeated after a fault at Apple, or something could be made twice.
            if attempt < 4 and (error.code == 429 or (error.code >= 500 and method == "GET")):
                time.sleep(PAUSE)
                continue
            sys.exit(f"{method} {path}: {error.code}\n{error.read().decode(errors='replace')}")


def get(path, **options):
    """All entries of a list, or the one thing at this address."""
    query = urllib.parse.urlencode({name.replace("__", "[") + ("]" if "__" in name else ""): v for name, v in options.items()})
    answer = call("GET", path + ("?" + query if query else ""))
    data = answer.get("data")
    while isinstance(data, list) and (following := answer.get("links", {}).get("next")):
        answer = call("GET", following)
        data += answer["data"]
    return data


def thing(kind, name=None, **others):
    """The body of a request. Others are what it belongs to, as name=(kind, ID) or a list of those."""

    def link(target):
        return [link(t) for t in target] if isinstance(target, list) else {"type": target[0], "id": target[1]}

    body = {"type": kind}
    if name:
        body["id"] = name
    if attributes := others.pop("attributes", None):
        body["attributes"] = attributes
    if others:
        body["relationships"] = {key: {"data": link(target)} for key, target in others.items()}
    return body


def say(text):
    """GitHub shows these lines on the page of the run."""
    print(("::notice::" if os.environ.get("GITHUB_ACTIONS") else "") + text, flush=True)


def text(name):
    return (TEXTS / f"{name}.txt").read_text(encoding="utf-8").strip()


def find_app():
    apps = [a for a in get("/v1/apps", filter__bundleId=BUNDLE) if a["attributes"]["bundleId"] == BUNDLE]
    return apps[0]["id"] if apps else sys.exit(f"App Store Connect has no app {BUNDLE}. Make its record on the website first.")


def versions_of(app):
    return get(f"/v1/apps/{app}/appStoreVersions", filter__platform="IOS", limit=200)


def state(version):
    return version["attributes"]["appVersionState"]


def wait_for_build(app, version, number):
    end = time.monotonic() + WAIT
    while time.monotonic() < end:
        options = {"filter__app": app, "filter__version": number, "filter__preReleaseVersion.version": version}
        builds = get("/v1/builds", **options)
        found = builds[0]["attributes"]["processingState"] if builds else "not there yet"
        print(f"Build {number}: {found}", flush=True)
        if found == "VALID":
            return builds[0]["id"]
        if found in ("FAILED", "INVALID"):
            sys.exit("Apple cannot use this build. The reason is in a mail to the owner of the account.")
        time.sleep(PAUSE)
    sys.exit("Apple is still working on the build. Run this job again later.")


def localization(path, kind, parent, **needed):
    """The English part of a version or of the app. Apple makes it by itself in most cases."""
    for entry in get(path, limit=200):
        if entry["attributes"]["locale"] == LOCALE:
            return entry["id"]
    return call("POST", f"/v1/{kind}", thing(kind, attributes={"locale": LOCALE, **needed}, **parent))["data"]["id"]


def version_texts(version):
    parent = {"appStoreVersion": ("appStoreVersions", version)}
    return localization(f"/v1/appStoreVersions/{version}/appStoreVersionLocalizations", "appStoreVersionLocalizations", parent)


def prepare(number, build_number):
    app = find_app()
    build = wait_for_build(app, number, build_number)
    say(f"Build {build_number} of version {number} is in TestFlight.")

    versions = versions_of(app)
    current = next((v for v in versions if state(v) in EDITABLE), None)
    if current:
        version = current["id"]
        body = thing("appStoreVersions", version, attributes={"versionString": number}, build=("builds", build))
        call("PATCH", f"/v1/appStoreVersions/{version}", body)
    else:
        busy = [v for v in versions if state(v) not in RELEASED]
        if busy:
            say(f"Version {busy[0]['attributes']['versionString']} is {state(busy[0])}, so the App Store page was not changed.")
            return
        # MANUAL: also after the review, a person decides when it appears in the store.
        attributes = {"platform": "IOS", "versionString": number, "releaseType": "MANUAL"}
        body = thing("appStoreVersions", attributes=attributes, app=("apps", app), build=("builds", build))
        version = call("POST", "/v1/appStoreVersions", body)["data"]["id"]

    fields = {
        "description": text("description"),
        "keywords": text("keywords"),
        "marketingUrl": text("marketing_url"),
        "promotionalText": text("promotional_text"),
        "supportUrl": text("support_url"),
    }
    # Apple refuses news in the first version, and wants them in each later one.
    released = sorted((v for v in versions if state(v) in RELEASED), key=lambda v: state(v) != "READY_FOR_DISTRIBUTION")
    if before := next(iter(released), None):
        news = text("release_notes")
        old = get(f"/v1/appStoreVersions/{before['id']}/appStoreVersionLocalizations", limit=200)
        if news and all(entry["attributes"].get("whatsNew") != news for entry in old):
            fields["whatsNew"] = news
        else:
            say("release_notes.txt has nothing new. Write what is new on the website before you submit the version.")
    entry = version_texts(version)
    call("PATCH", f"/v1/appStoreVersionLocalizations/{entry}", thing("appStoreVersionLocalizations", entry, attributes=fields))

    # The name and the subtitle belong to the app, and can be changed together with a version.
    info = next((i for i in get(f"/v1/apps/{app}/appInfos") if i["attributes"].get("state") in EDITABLE), None)
    if info:
        path = f"/v1/appInfos/{info['id']}/appInfoLocalizations"
        parent = {"appInfo": ("appInfos", info["id"])}
        fields = {"name": text("name"), "subtitle": text("subtitle"), "privacyPolicyUrl": text("privacy_url")}
        entry = localization(path, "appInfoLocalizations", parent, name=fields["name"])
        call("PATCH", f"/v1/appInfoLocalizations/{entry}", thing("appInfoLocalizations", entry, attributes=fields))

    # The person Apple can call is entered on the website, because this repository is public.
    kind, notes = "appStoreReviewDetails", {"notes": text("review_notes")}
    with_detail = call("GET", f"/v1/appStoreVersions/{version}?include=appStoreReviewDetail")
    if detail := next((i["id"] for i in with_detail.get("included", []) if i["type"] == kind), None):
        call("PATCH", f"/v1/{kind}/{detail}", thing(kind, detail, attributes=notes))
    else:
        call("POST", f"/v1/{kind}", thing(kind, attributes=notes, appStoreVersion=("appStoreVersions", version)))
    say(f"Version {number} is ready to look at in App Store Connect. Nothing was submitted.")


def upload(library, file, name):
    """Reserves the picture, sends its parts and waits until Apple has checked it."""
    kind, data = "appAssetLibraryImages", file.read_bytes()
    attributes = {
        "fileName": file.name,
        "fileSize": len(data),
        "category": "APP_SCREENSHOTS_AND_PREVIEWS",
        "referenceName": name,
    }
    body = thing(kind, attributes=attributes, assetLibrary=("appAssetLibraries", library))
    image = call("POST", f"/v1/{kind}", body)["data"]
    for part in image["attributes"]["uploadOperations"]:
        headers = {h["name"]: h["value"] for h in part.get("requestHeaders", [])}
        piece = data[part["offset"] : part["offset"] + part["length"]]
        urllib.request.urlopen(urllib.request.Request(part["url"], piece, headers, method=part["method"]), timeout=300).close()
    call("PATCH", f"/v1/{kind}/{image['id']}", thing(kind, image["id"], attributes={"uploaded": True}))
    end = time.monotonic() + WAIT
    while time.monotonic() < end:
        attributes = get(f"/v1/{kind}/{image['id']}")["attributes"]
        if attributes["state"] == "FAILED":
            sys.exit(f"Apple refuses {file}: {attributes.get('stateDetails')}")
        if attributes["state"] not in ("AWAITING_UPLOAD", "UPLOAD_COMPLETE"):
            return image["id"]
        time.sleep(PAUSE / 10)
    sys.exit(f"Apple is still working on {file}. Try again later.")


def groups_for(catalog, file):
    """The devices whose pictures have the size of this one. Apple asks to look them up each time."""
    head = file.read_bytes()[:24]
    if head[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{file} is not a PNG picture.")
    width, height = struct.unpack(">II", head[16:])
    specs = set()
    for spec in catalog["imageSpecs"]:
        size = spec["dimensions"]
        if size["minWidth"] <= width <= size["maxWidth"] and size["minHeight"] <= height <= size["maxHeight"]:
            specs.add(spec["specId"])
    mappings = next(t for t in catalog["placementTypes"] if t["placementTypeId"] == "APP_SCREENSHOT")["specMappings"]
    groups = [m["placementGroupId"] for m in mappings if specs & set(m["specs"])]
    return groups or sys.exit(f"The App Store takes no pictures of {width} x {height}, the size of {file}.")


def pictures(folder):
    folders = {f: sorted(f.glob("*.png")) for f in sorted(Path(folder).iterdir()) if f.is_dir()}
    folders = {f: files for f, files in folders.items() if files}
    if not folders:
        sys.exit(f"There are no folders with PNG pictures in {folder}.")
    app = find_app()
    version = next((v for v in versions_of(app) if state(v) in EDITABLE), None)
    if not version:
        sys.exit("No version is being prepared, and only such a one can get new pictures.")
    entry = version_texts(version["id"])
    catalog = get("/v1/appAssetLibraryRefData")[0]["attributes"]
    plan = [(files, groups_for(catalog, files[0])) for files in folders.values()]
    library = get(f"/v1/apps/{app}/assetLibrary")["id"]
    there = {
        image["attributes"].get("referenceName"): image["id"]
        for image in get(f"/v1/appAssetLibraries/{library}/images", limit=200)
        if image["attributes"]["state"] not in ("AWAITING_UPLOAD", "UPLOAD_COMPLETE", "FAILED", "REJECTED", "ARCHIVED")
    }
    kind, full = "appAssetLibraryPlacements", set()
    parent = {"appStoreVersionLocalization": ("appStoreVersionLocalizations", entry)}
    for files, groups in plan:
        images = []
        for file in files:
            # With a part of the checksum, so that the same picture is sent only once.
            name = f"{file.parent.name} {file.stem} {hashlib.sha256(file.read_bytes()).hexdigest()[:12]}"
            if name not in there:
                print(f"Upload {name}", flush=True)
                there[name] = upload(library, file, name)
            images.append(there[name])
        for group in groups:
            if group in full:
                continue
            full.add(group)
            options = {"filter__placementType": "APP_SCREENSHOT", "filter__placementGroup": group, "limit": 200}
            for old in get(f"/v1/appStoreVersionLocalizations/{entry}/placements", **options):
                call("DELETE", f"/v1/{kind}/{old['id']}")
            order = []
            for image in images:
                attributes = {"placementType": "APP_SCREENSHOT", "placementGroup": group}
                body = thing(kind, attributes=attributes, image=("appAssetLibraryImages", image), **parent)
                order.append((kind, call("POST", f"/v1/{kind}", body)["data"]["id"]))
            ordering = "appAssetLibraryPlacementOrderingRequests"
            body = thing(ordering, attributes={"placementGroup": group}, orderedPlacements=order, **parent)
            call("POST", f"/v1/{ordering}", body)
            print(f"{group}: {len(images)} pictures")


def main():
    if len(sys.argv) == 4 and sys.argv[1] == "prepare":
        prepare(sys.argv[2], sys.argv[3])
    elif len(sys.argv) == 3 and sys.argv[1] == "pictures":
        pictures(sys.argv[2])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
