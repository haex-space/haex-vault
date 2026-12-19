#!/usr/bin/env python3
"""Spec 124 (FR-016): the install methods and their tests agree.

Checks `packaging/install-methods.json`:

- it follows `packaging/install-methods.schema.json` (the subset of JSON Schema that file uses is
  evaluated here, so CI needs no extra package);
- method ids are unique;
- every download pattern names a file the release builds (read from desktop-release.yml and
  android-release.yml), and every file the release builds has a method, apart from the files whose
  test is still to come (NOT_YET_TESTED, emptied by spec 124 PR B and C);
- every `candidate.from` occurs in the method's install commands;
- the commands name only amd64 / x86_64 (FR-010);
- `.github/workflows/install-tests.yml` has a job for every platform the methods are tested on.

Every failure names the method and, where there is one, the system.
"""

from __future__ import annotations

import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_test_matrix  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
METHODS = ROOT / "packaging" / "install-methods.json"
SCHEMA = ROOT / "packaging" / "install-methods.schema.json"
DESKTOP_WORKFLOW = ROOT / ".github" / "workflows" / "desktop-release.yml"
ANDROID_WORKFLOW = ROOT / ".github" / "workflows" / "android-release.yml"
TESTS_WORKFLOW = ROOT / ".github" / "workflows" / "install-tests.yml"

# Release files that are published without an install test yet. Spec 124 PR B adds the Windows and
# macOS tests, PR C the Android one; each removes its files here. A file listed here that a method
# covers is an error, so the list cannot outlive its reason.
NOT_YET_TESTED = {
    "haexvault-{version}-windows-x86_64.exe",
    "haexvault-{version}-windows-x86_64.msi",
    "haexvault-{version}-macos-aarch64.dmg",
    "haexvault-{version}-macos-x86_64.dmg",
    "haexvault-{version}-arm64.apk",
    "haexvault-{version}-x86_64.apk",
}

# Tauri's bundle names and the file extension `desktop-release.yml` gives each installer.
BUNDLE_EXTENSIONS = {
    "deb": "deb",
    "rpm": "rpm",
    "appimage": "AppImage",
    "nsis": "exe",
    "msi": "msi",
    "dmg": "dmg",
}

# Keep the tested distribution bound to its approved container image independently of the registry.
# Otherwise a registry edit could label Debian checks as Ubuntu while Docker runs a different OS.
LINUX_SYSTEM_IMAGES = {
    "Ubuntu 24.04": "ubuntu:24.04",
    "Debian 13": "debian:13",
    "Fedora 43": "fedora:43",
    "openSUSE Tumbleweed": "opensuse/tumbleweed",
}

FOREIGN_ARCHITECTURES = re.compile(r"\b(arm64|aarch64|i386|i686|armhf)\b")


# --- JSON Schema, the subset install-methods.schema.json uses ------------------------------------


def _type_ok(value: object, expected: str) -> bool:
    return {
        "object": isinstance(value, dict),
        "array": isinstance(value, list),
        "string": isinstance(value, str),
        "boolean": isinstance(value, bool),
        "integer": isinstance(value, int) and not isinstance(value, bool),
    }[expected]


def _json_equal(actual: object, expected: object) -> bool:
    # Python treats booleans as integers (`True == 1`), but JSON Schema does not. Keep JSON's
    # numeric equality so 1 and 1.0 still compare equal.
    if isinstance(actual, bool) or isinstance(expected, bool):
        return isinstance(actual, bool) and isinstance(expected, bool) and actual == expected
    return actual == expected


def _matches(value: object, schema: dict, root: dict) -> bool:
    return not validate(value, schema, root, "$")


def validate(value: object, schema: dict, root: dict, where: str) -> list[str]:
    if "$ref" in schema:
        name = schema["$ref"].removeprefix("#/$defs/")
        return validate(value, root["$defs"][name], root, where)
    errors: list[str] = []
    if "type" in schema and not _type_ok(value, schema["type"]):
        return [f"{where}: expected {schema['type']}"]
    if "const" in schema and not _json_equal(value, schema["const"]):
        errors.append(f"{where}: must be {schema['const']!r}")
    if "enum" in schema and value not in schema["enum"]:
        errors.append(f"{where}: {value!r} is not one of {schema['enum']}")
    if isinstance(value, str):
        if "pattern" in schema and not re.search(schema["pattern"], value):
            errors.append(f"{where}: {value!r} does not match {schema['pattern']}")
        if len(value) < schema.get("minLength", 0):
            errors.append(f"{where}: is empty")
    if isinstance(value, list):
        if len(value) < schema.get("minItems", 0):
            errors.append(f"{where}: needs at least {schema['minItems']} entries")
        for index, item in enumerate(value):
            errors += validate(item, schema.get("items", {}), root, f"{where}[{index}]")
    if isinstance(value, dict):
        properties = schema.get("properties", {})
        for key in schema.get("required", []):
            if key not in value:
                errors.append(f"{where}: misses {key!r}")
        if schema.get("additionalProperties") is False:
            for key in value:
                if key not in properties:
                    errors.append(f"{where}: unknown key {key!r}")
        for key, sub in properties.items():
            if key in value:
                errors += validate(value[key], sub, root, f"{where}.{key}")
    for rule in schema.get("allOf", []):
        if "if" in rule:
            if _matches(value, rule["if"], root):
                errors += validate(value, rule["then"], root, where)
        else:
            errors += validate(value, rule, root, where)
    if "not" in schema and _matches(value, schema["not"], root):
        errors.append(f"{where}: must not have {schema['not'].get('required', schema['not'])}")
    if "oneOf" in schema:
        fitting = sum(_matches(value, option, root) for option in schema["oneOf"])
        if fitting != 1:
            errors.append(f"{where}: must fit exactly one of {schema['oneOf']} (fits {fitting})")
    return errors


# --- What the release builds ---------------------------------------------------------------------


def release_files(desktop: str, android: str) -> set[str]:
    """File names (with `{version}`) the release workflows produce."""
    files: set[str] = set()
    for platform, bundles in re.findall(
        r"- name: ([a-z0-9_-]+)\n(?:\s+\w+: .*\n)*?\s+bundles: ([a-z,]+)", desktop
    ):
        for bundle in bundles.split(","):
            files.add(f"haexvault-{{version}}-{platform}.{BUNDLE_EXTENSIONS[bundle]}")
    abis = re.search(r"for abi in ([a-z0-9_ ]+); do", android)
    for abi in abis.group(1).split() if abis else []:
        files.add(f"haexvault-{{version}}-{abi}.apk")
    return files


# --- The checks ----------------------------------------------------------------------------------


def check(
    data: dict, schema: dict, built: set[str], tests_workflow: str
) -> list[str]:
    errors = validate(data, schema, schema, "install-methods.json")
    if errors:
        return errors
    methods = data["methods"]

    seen: set[str] = set()
    for method in methods:
        if method["id"] in seen:
            errors.append(f"{method['id']}: id used twice")
        seen.add(method["id"])

    covered: set[str] = set()
    tested: set[str] = set()
    for method in methods:
        name = method["id"]
        for pattern in method.get("files", []):
            covered.add(pattern)
            if pattern not in built:
                errors.append(f"{name}: no release workflow builds {pattern}")
        for system in method["systems"]:
            selected = system.get("files", method.get("files", []))
            tested.update(selected)
            if method["platform"] == "linux":
                expected_image = LINUX_SYSTEM_IMAGES.get(system["name"])
                if expected_image is None:
                    errors.append(f"{name} on {system['name']}: no approved Linux test image")
                elif system.get("image") != expected_image:
                    errors.append(
                        f"{name} on {system['name']}: image must be {expected_image!r}, "
                        f"not {system.get('image')!r}"
                    )
            for pattern in system.get("files", []):
                if pattern not in method.get("files", []):
                    errors.append(f"{name} on {system['name']}: {pattern} is not a file of the method")
        commands = method.get("commands", {})
        for replacement in method.get("candidate", []):
            if replacement["from"] not in commands.get("install", ""):
                errors.append(f"{name}: candidate text {replacement['from']!r} is not in the install commands")
        for key, command in commands.items():
            foreign = FOREIGN_ARCHITECTURES.search(command)
            if foreign:
                errors.append(f"{name}: {key} command names {foreign.group(1)}, only amd64/x86_64 is built")

    for pattern in sorted(built - covered - NOT_YET_TESTED):
        errors.append(f"{pattern}: the release publishes it, but no install method tests it")
    for pattern in sorted(covered - tested):
        errors.append(f"{pattern}: declared by an install method, but no system tests it")
    for pattern in sorted(NOT_YET_TESTED & covered):
        errors.append(f"{pattern}: has a method now, remove it from NOT_YET_TESTED")

    for part in install_test_matrix.PARTS:
        for platform, tests in install_test_matrix.entries(methods, part, "0.0.0").items():
            if tests and f"fromJSON(needs.matrix.outputs.{platform})" not in tests_workflow:
                names = sorted({f"{t['method']} on {t['system']}" for t in tests})
                errors.append(f"install-tests.yml has no {platform} job for: {', '.join(names)}")
    return errors


def main() -> int:
    errors = check(
        json.loads(METHODS.read_text(encoding="utf-8")),
        json.loads(SCHEMA.read_text(encoding="utf-8")),
        release_files(
            DESKTOP_WORKFLOW.read_text(encoding="utf-8"),
            ANDROID_WORKFLOW.read_text(encoding="utf-8"),
        ),
        TESTS_WORKFLOW.read_text(encoding="utf-8"),
    )
    for error in errors:
        print(f"install methods: {error}", file=sys.stderr)
    if errors:
        return 1
    print("Install methods checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
