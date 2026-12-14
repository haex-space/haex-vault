"""Validated types and parsing for persisted review ledgers."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Callable, NotRequired, TypedDict


class Resolution(TypedDict):
    by: str
    reason: str
    round: int
    at: str


class FindingEntry(TypedDict):
    id: str
    file: str
    anchor: list[str]
    fingerprint: str
    title: str
    details: str
    tag: str
    severity: int
    confidence: int
    start_line: int
    end_line: int
    proposal: str | None
    status: str
    first_round: int
    reopened: int
    seen: int
    last_round: int
    thread: str | None
    resolution: NotRequired[Resolution]


class ReviewRound(TypedDict):
    round: int
    head: str
    at: str


class Ledger(TypedDict):
    version: int
    scope: str
    round: int
    findings: list[FindingEntry]
    rounds: list[ReviewRound]


def _object(value: object, where: str) -> dict[str, object]:
    if not isinstance(value, dict) or not all(isinstance(key, str) for key in value):
        raise ValueError(f"{where} must be an object with string keys")
    return {key: item for key, item in value.items()}


def _text(raw: dict[str, object], key: str, where: str) -> str:
    value = raw.get(key)
    if not isinstance(value, str) or not value:
        raise ValueError(f"{where}.{key} must be a non-empty string")
    return value


def _number(raw: dict[str, object], key: str, where: str, minimum: int = 0) -> int:
    value = raw.get(key)
    if not isinstance(value, int) or isinstance(value, bool) or value < minimum:
        raise ValueError(f"{where}.{key} must be an integer of at least {minimum}")
    return value


def _optional_text(raw: dict[str, object], key: str, where: str) -> str | None:
    value = raw.get(key)
    if value is not None and (not isinstance(value, str) or not value):
        raise ValueError(f"{where}.{key} must be a non-empty string or null")
    return value


def _parse_ledger(
    raw_value: object,
    scope: str,
    schema_version: int,
    tags: set[str],
    statuses: tuple[str, ...],
    repo_file: Callable[[str], Path | None],
    fingerprint: Callable[[str, list[str]], str],
) -> Ledger:
    raw = _object(raw_value, "ledger")
    if _number(raw, "version", "ledger", 1) != schema_version:
        raise ValueError("unsupported schema version")
    if _text(raw, "scope", "ledger") != scope:
        raise ValueError("scope does not match the requested ledger")
    round_number = _number(raw, "round", "ledger")

    raw_findings = raw.get("findings")
    if not isinstance(raw_findings, list):
        raise ValueError("ledger.findings must be an array")
    findings: list[FindingEntry] = []
    for index, value in enumerate(raw_findings):
        where = f"ledger.findings[{index}]"
        item = _object(value, where)
        anchor_value = item.get("anchor")
        if (
            not isinstance(anchor_value, list)
            or not anchor_value
            or not all(isinstance(line, str) and line for line in anchor_value)
        ):
            raise ValueError(f"{where}.anchor must be an array of non-empty strings")
        status = _text(item, "status", where)
        if status not in statuses:
            raise ValueError(f"{where}.status is not a ledger status")
        tag = _text(item, "tag", where)
        if tag not in tags:
            raise ValueError(f"{where}.tag is not a ledger tag")
        severity = _number(item, "severity", where, 1)
        confidence = _number(item, "confidence", where)
        if severity > 5 or confidence > 10:
            raise ValueError(f"{where} has an out-of-range severity or confidence")
        start_line = _number(item, "start_line", where, 1)
        end_line = _number(item, "end_line", where, start_line)
        proposal = _optional_text(item, "proposal", where)
        resolution_value = item.get("resolution")
        file = _text(item, "file", where)
        repo_file(file)
        expected_fingerprint = fingerprint(file, anchor_value)
        stored_fingerprint = _text(item, "fingerprint", where)
        if stored_fingerprint != expected_fingerprint:
            raise ValueError(f"{where}.fingerprint does not match its file and anchor")
        first_round = _number(item, "first_round", where, 1)
        last_round = _number(item, "last_round", where, first_round)
        if last_round > round_number:
            raise ValueError(f"{where}.last_round is ahead of the ledger")
        if (status == statuses[0]) == (resolution_value is not None):
            raise ValueError(f"{where}.resolution does not match its status")
        finding: FindingEntry = {
            "id": _text(item, "id", where),
            "file": file,
            "anchor": anchor_value,
            "fingerprint": stored_fingerprint,
            "title": _text(item, "title", where),
            "details": _text(item, "details", where),
            "tag": tag,
            "severity": severity,
            "confidence": confidence,
            "start_line": start_line,
            "end_line": end_line,
            "proposal": proposal,
            "status": status,
            "first_round": first_round,
            "reopened": _number(item, "reopened", where),
            "seen": _number(item, "seen", where, 1),
            "last_round": last_round,
            "thread": _optional_text(item, "thread", where),
        }
        if resolution_value is not None:
            resolution = _object(resolution_value, f"{where}.resolution")
            finding["resolution"] = {
                "by": _text(resolution, "by", f"{where}.resolution"),
                "reason": _text(resolution, "reason", f"{where}.resolution"),
                "round": _number(resolution, "round", f"{where}.resolution", 1),
                "at": _text(resolution, "at", f"{where}.resolution"),
            }
            if finding["resolution"]["round"] > round_number:
                raise ValueError(f"{where}.resolution.round is ahead of the ledger")
        findings.append(finding)

    raw_rounds = raw.get("rounds", [])
    if not isinstance(raw_rounds, list):
        raise ValueError("ledger.rounds must be an array")
    rounds: list[ReviewRound] = []
    for index, value in enumerate(raw_rounds):
        where = f"ledger.rounds[{index}]"
        item = _object(value, where)
        rounds.append(
            {
                "round": _number(item, "round", where, 1),
                "head": _text(item, "head", where),
                "at": _text(item, "at", where),
            }
        )

    return {
        "version": schema_version,
        "scope": scope,
        "round": round_number,
        "findings": findings,
        "rounds": rounds,
    }


def load_ledger(
    path: Path,
    scope: str,
    schema_version: int,
    tags: set[str],
    statuses: tuple[str, ...],
    repo_file: Callable[[str], Path | None],
    fingerprint: Callable[[str, list[str]], str],
) -> Ledger:
    if not path.exists():
        return {"version": schema_version, "scope": scope, "round": 0, "findings": [], "rounds": []}
    value = json.loads(path.read_text(encoding="utf-8"))
    return _parse_ledger(value, scope, schema_version, tags, statuses, repo_file, fingerprint)
