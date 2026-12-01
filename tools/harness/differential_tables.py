#!/usr/bin/env python3
"""Compare a Rust table reader against fmsave, field by field.

fmsave stays the oracle while the Rust readers are ported table by table. This harness checks
one table at a time: it reads the table with fmsave, reads the same table from the Rust `fm`
CLI, joins the two by a stable key, and reports the first few differing field paths per row.

    tools/harness/differential_tables.py --table clubs SAVE [SAVE ...]
    tools/harness/differential_tables.py --table players --limit 500 SAVE
    tools/harness/differential_tables.py --table clubs --discover
    tools/harness/differential_tables.py --table clubs --self-check SAVE

The Rust side runs `target/release/fm <table> <save> --json` and emits one JSON object per
line, in the nested shape produced by fmsave.export.record_to_dict(record, json_ready=True).
Table names accept either the reference's underscores or the Rust CLI's hyphens.

`--self-check` runs fmsave for both sides, which proves the comparison logic itself: it must
report zero mismatches, and `--corrupt N` (self-check only) must flip one value in row N on
the "Rust" side and be caught.
`--ordered` compares one pair of rows at a time and checks their order. Use it for large
player and statistics exports that already share the same order.

Rows are joined by `uid` where the record has one, else `id`, else -- there being no stable
key -- by the record's whole content. Rows present on one side only are always reported and
never silently dropped.

Only the standard library is used here; fmsave is imported only inside the subprocess that
runs with the scout virtualenv.
"""

from __future__ import annotations

import argparse
import json
import math
import os
from collections import defaultdict
from contextlib import contextmanager
from dataclasses import dataclass, field
from itertools import zip_longest
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile

ROOT = Path(__file__).resolve().parent.parent.parent
FM = ROOT / "target" / "release" / "fm"
SCOUT = Path(os.environ.get("FM27_SCOUT", Path.home() / "Games/FM27-test/scout"))
VENV_PYTHON = Path(os.environ.get("FM27_SCOUT_VENV", SCOUT / ".venv/bin/python"))
# A build measured here but not released in fmsave is registered from `tools/gen/layouts/`
# before fmsave opens a save, so a save of that build can be compared too.
MEASURED_LAYOUTS_DIRECTORY = ROOT / "tools" / "gen" / "layouts"

# The one walk both the harnesses and the window use, so a save in a sub-folder is checked.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from save_search import discover  # noqa: E402

FLOAT_REL_TOL = 1e-6
FLOAT_ABS_TOL = 1e-9
MAX_VALUE_LEN = 80
MAX_SAMPLE_ROWS = 5
MAX_DIFF_ROWS_SHOWN = 10

# Rows are joined on these fields, in order, when present. A row with neither is joined on
# its whole content instead (there is no stable key to align fields on).
KEY_FIELDS = ("uid", "id")
NO_KEY = "<no stable key>"


class TableError(Exception):
    """A table comparison could not be run at all (not a difference)."""


@dataclass
class TableDiff:
    """What comparing one table on one save found."""

    rows_compared: int = 0
    fields_compared: int = 0
    mismatches: int = 0  # differing leaf field paths
    fields_not_compared: int = 0  # leaves excluded by --only-fields, reported, never hidden
    only_rust: list[tuple[object, dict]] = field(default_factory=list)
    only_fmsave: list[tuple[object, dict]] = field(default_factory=list)
    # (key, [(path, rust_value, fmsave_value), ...]) for the rows that differed.
    diffs: list[tuple[object, list[tuple[str, object, object]]]] = field(default_factory=list)

    def ok(self) -> bool:
        return not (self.mismatches or self.only_rust or self.only_fmsave)


FMSAVE_SCRIPT = r"""
import json, sys, warnings
warnings.simplefilter("ignore")
import fmsave

include_path, measured_path = sys.argv[5], sys.argv[6]
if include_path:
    sys.path.insert(0, include_path)
if measured_path:
    import measured_layouts
    measured_layouts.install(fmsave._layouts, __import__("pathlib").Path(measured_path))

save_path, table, limit_text, names_path = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
limit = int(limit_text) if limit_text != "-" else None
save = fmsave.open(save_path, strict=False, competition_names=names_path or None)
try:
    records = getattr(save, table)()
except AttributeError as error:
    raise SystemExit(f"fmsave has no table {table!r}: {error}")
for index, record in enumerate(records):
    if limit is not None and index >= limit:
        break
    flattened = fmsave.export.record_to_dict(record, json_ready=True)
    print(json.dumps(flattened, ensure_ascii=False))
"""


def run_fmsave(
    save: Path, table: str, limit: int | None, names: Path | None = None
) -> list[dict]:
    """Read one table through fmsave in the scout virtualenv, as a list of record dicts."""
    limit_text = "-" if limit is None else str(limit)
    result = subprocess.run(
        [
            str(VENV_PYTHON),
            "-c",
            FMSAVE_SCRIPT,
            str(save),
            table.replace("-", "_"),
            limit_text,
            str(names) if names else "",
            str(MEASURED_LAYOUTS_DIRECTORY.parent),
            str(MEASURED_LAYOUTS_DIRECTORY),
        ],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        message = result.stderr.strip() or result.stdout.strip()
        raise TableError(f"fmsave failed:\n{message}")
    rows: list[dict] = []
    for line in result.stdout.splitlines():
        if not line.strip():
            continue
        try:
            rows.append(json.loads(line))
        except json.JSONDecodeError as error:
            raise TableError(f"fmsave emitted a line that is not JSON: {error}")
    return rows


@contextmanager
def jsonl_rows(command: list[str], label: str):
    """Yield complete rows and keep stderr available without blocking on a full pipe."""
    with TemporaryFile(mode="w+", encoding="utf-8") as errors:
        process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=errors, text=True)
        assert process.stdout is not None

        def decode_rows():
            for line in process.stdout:
                if line.strip():
                    try:
                        yield json.loads(line)
                    except json.JSONDecodeError as error:
                        raise TableError(f"{label} emitted a line that is not JSON: {error}") from error
            status = process.wait()
            if status:
                errors.seek(0)
                raise TableError(f"{label} failed (exit {status}):\n{errors.read().strip()}")

        try:
            yield decode_rows()
        finally:
            if process.poll() is None:
                process.kill()
            process.stdout.close()
            process.wait()


def compare_ordered(save: Path, table: str, args: argparse.Namespace) -> TableDiff:
    limit = "-" if args.limit is None else str(args.limit)
    names = getattr(args, "names", None)
    reference = [
        str(VENV_PYTHON),
        "-c",
        FMSAVE_SCRIPT,
        str(save),
        table.replace("-", "_"),
        limit,
        str(names) if names else "",
    ]
    actual = [str(FM), table.replace("_", "-"), str(save), "--json"]
    if names:
        actual.extend(("--names", str(names)))
    if args.limit is not None:
        actual.extend(("--limit", limit))
    if args.self_check:
        actual = reference
    result = TableDiff()
    missing = object()
    actual_label = "fmsave self-check" if args.self_check else f"fm {table}"
    with jsonl_rows(reference, "fmsave") as expected_rows, jsonl_rows(actual, actual_label) as actual_rows:
        for index, (expected, row) in enumerate(zip_longest(expected_rows, actual_rows, fillvalue=missing)):
            if expected is missing or row is missing:
                source = "fmsave" if expected is missing else actual_label
                raise TableError(f"{source} ended before its counterpart at row {index + 1}")
            if args.corrupt == index:
                corrupt_row([row], 0)
            if args.only_fields:
                selected = select_fields(expected, args.only_fields)
                result.fields_not_compared += count_leaf_fields(expected) - count_leaf_fields(selected)
                expected, row = selected, select_fields(row, args.only_fields)
            diff = compare_records(row, expected, args.max_diffs)
            result.rows_compared += 1
            result.fields_compared += diff["leaves"]
            result.mismatches += diff["mismatches"]
            if diff["mismatches"] and len(result.diffs) < MAX_DIFF_ROWS_SHOWN:
                result.diffs.append((row_key(expected) or ("row", index + 1), diff["diffs"]))
    if args.corrupt is not None and not 0 <= args.corrupt < result.rows_compared:
        raise TableError(f"--corrupt {args.corrupt} is outside the {result.rows_compared} rows read")
    return result


def run_rust(
    save: Path,
    table: str,
    limit: int | None,
    self_check: bool,
    corrupt: int | None,
    names: Path | None = None,
) -> list[dict]:
    """Read one table through the Rust CLI, or through fmsave when --self-check is set."""
    if self_check:
        rows = run_fmsave(save, table, limit, names)
        if corrupt is not None:
            corrupt_row(rows, corrupt)
        return rows

    command = [str(FM), table.replace("_", "-"), str(save), "--json"]
    if names:
        command.extend(("--names", str(names)))
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        message = result.stderr.strip() or result.stdout.strip()
        raise TableError(f"fm {table} failed (exit {result.returncode}):\n{message}")
    rows: list[dict] = []
    for line in result.stdout.splitlines():
        if not line.strip():
            continue
        try:
            rows.append(json.loads(line))
        except json.JSONDecodeError as error:
            raise TableError(f"fm {table} emitted a line that is not JSON: {error}")
    if limit is not None:
        rows = rows[:limit]
    return rows


def row_key(record: dict) -> tuple[str, object] | None:
    """The stable key for a row: uid, then id, else None (join by whole content)."""
    for field_name in KEY_FIELDS:
        if field_name in record:
            return (field_name, record[field_name])
    return None


def _float_equal(left: float, right: float) -> bool:
    if math.isnan(left) and math.isnan(right):
        return True
    return math.isclose(left, right, rel_tol=FLOAT_REL_TOL, abs_tol=FLOAT_ABS_TOL)


def _scalar_equal(left: object, right: object) -> bool:
    """Floats compare with tolerance; everything else compares exactly, by JSON type."""
    if isinstance(left, bool) or isinstance(right, bool):
        return type(left) is type(right) and left == right
    if isinstance(left, float) and isinstance(right, float):
        return _float_equal(left, right)
    if type(left) is not type(right):
        return False
    return left == right


def compare_records(rust: dict, reference: dict, report_limit: int) -> dict:
    """Recursively compare a Rust-side record against the fmsave record.

    Returns {"diffs": [(path, rust, fmsave), ...] (up to report_limit), "leaves": number of
    leaf comparisons performed, "mismatches": number of differing leaves (uncapped)}.
    """
    acc: dict = {"diffs": [], "leaves": 0, "mismatches": 0}

    def walk(l: object, r: object, path: str) -> None:
        # l is the Rust side, r the fmsave side, so a diff is reported as (path, rust, fmsave).
        if isinstance(l, dict) and isinstance(r, dict):
            keys = list(l.keys())
            keys.extend(key for key in r.keys() if key not in l)
            for key in keys:
                child = f"{path}.{key}" if path else str(key)
                if key not in l:
                    acc["leaves"] += 1
                    acc["mismatches"] += 1
                    if len(acc["diffs"]) < report_limit:
                        acc["diffs"].append((child, "<missing>", r[key]))
                elif key not in r:
                    acc["leaves"] += 1
                    acc["mismatches"] += 1
                    if len(acc["diffs"]) < report_limit:
                        acc["diffs"].append((child, l[key], "<missing>"))
                else:
                    walk(l[key], r[key], child)
        elif isinstance(l, list) and isinstance(r, list):
            if len(l) != len(r):
                acc["leaves"] += 1
                acc["mismatches"] += 1
                if len(acc["diffs"]) < report_limit:
                    acc["diffs"].append(
                        (path or "<root>", f"[{len(l)} items]", f"[{len(r)} items]")
                    )
                return
            for index, (item_l, item_r) in enumerate(zip(l, r)):
                walk(item_l, item_r, f"{path}[{index}]")
        else:
            acc["leaves"] += 1
            if not _scalar_equal(l, r):
                acc["mismatches"] += 1
                if len(acc["diffs"]) < report_limit:
                    acc["diffs"].append((path or "<root>", l, r))

    walk(rust, reference, "")
    return acc


def count_leaf_fields(value: object) -> int:
    if isinstance(value, dict):
        return sum(count_leaf_fields(v) for v in value.values())
    if isinstance(value, list):
        return sum(count_leaf_fields(v) for v in value)
    return 1


def canonical(value: object) -> tuple:
    """A hashable, type-tagged form of a record used to join rows with no stable key."""
    if isinstance(value, dict):
        return tuple(sorted((k, canonical(v)) for k, v in value.items()))
    if isinstance(value, list):
        return tuple(canonical(v) for v in value)
    if isinstance(value, bool):
        return ("bool", value)
    if isinstance(value, int):
        return ("int", value)
    if isinstance(value, float):
        if math.isnan(value):
            return ("float", "nan")
        if math.isinf(value):
            return ("float", "inf" if value > 0 else "-inf")
        return ("float", round(value, 12))
    if isinstance(value, str):
        return ("str", value)
    if value is None:
        return ("none",)
    return ("other", str(value))


def select_fields(record: dict, paths: list[str]) -> dict:
    """Reduce a record to the requested dotted paths, keeping its shape.

    A port in progress implements some of a record's fields and not others. Comparing only
    those would silently pass a half-finished decoder, so the count excluded here is carried
    into the report: what was skipped is always stated, never implied.
    """
    selected: dict = {}
    # The join key must survive selection, or rows can no longer be matched at all and every
    # difference degrades into an unrelated row appearing and disappearing.
    for key in KEY_FIELDS:
        if key in record:
            selected[key] = record[key]
    for path in paths:
        parts = path.split(".")
        node: object = record
        target = selected
        for part in parts[:-1]:
            if not isinstance(node, dict) or part not in node:
                node = None
                break
            node = node[part]
            target = target.setdefault(part, {})
        if not isinstance(node, dict) or parts[-1] not in node:
            continue
        target[parts[-1]] = node[parts[-1]]
    return selected


def compare_rows_sets(
    reference: list[dict], rust: list[dict], max_diffs: int, only_fields: list[str] | None = None
) -> TableDiff:
    result = TableDiff()
    if only_fields:
        result.fields_not_compared = sum(count_leaf_fields(r) for r in reference) - sum(
            count_leaf_fields(select_fields(r, only_fields)) for r in reference
        )
        reference = [select_fields(r, only_fields) for r in reference]
        rust = [select_fields(r, only_fields) for r in rust]

    ref_keyed: dict[tuple[str, object], list[dict]] = {}
    ref_unkeyed: dict[tuple, list[dict]] = defaultdict(list)
    for record in reference:
        key = row_key(record)
        if key is None:
            ref_unkeyed[canonical(record)].append(record)
        else:
            ref_keyed.setdefault(key, []).append(record)

    rust_unkeyed: list[dict] = []
    for record in rust:
        key = row_key(record)
        if key is None:
            rust_unkeyed.append(record)
            continue
        bucket = ref_keyed.get(key)
        if bucket:
            reference_row = bucket.pop(0)
            if not bucket:
                del ref_keyed[key]
            result.rows_compared += 1
            acc = compare_records(record, reference_row, max_diffs)
            result.fields_compared += acc["leaves"]
            if acc["mismatches"]:
                result.mismatches += acc["mismatches"]
                result.diffs.append((key, acc["diffs"]))
        else:
            result.only_rust.append((key, record))

    for key, bucket in ref_keyed.items():
        for record in bucket:
            result.only_fmsave.append((key, record))

    for record in rust_unkeyed:
        key = canonical(record)
        bucket = ref_unkeyed.get(key)
        if bucket:
            bucket.pop(0)
            if not bucket:
                del ref_unkeyed[key]
            result.rows_compared += 1
            result.fields_compared += count_leaf_fields(record)
        else:
            result.only_rust.append((NO_KEY, record))

    for bucket in ref_unkeyed.values():
        for record in bucket:
            result.only_fmsave.append((NO_KEY, record))

    return result


def first_leaf_path(record: dict) -> list[tuple[str, object]] | None:
    """The path to the first scalar leaf, skipping the row's own key fields (uid/id)."""

    def walk(value: object, path: list[tuple[str, object]], is_root: bool):
        if isinstance(value, dict):
            for key, item in value.items():
                if is_root and key in KEY_FIELDS:
                    continue
                yield from walk(item, path + [("k", key)], False)
        elif isinstance(value, list):
            for index, item in enumerate(value):
                yield from walk(item, path + [("i", index)], False)
        else:
            yield path

    for path in walk(record, [], True):
        return path
    return None


def corrupt_row(rows: list[dict], index: int) -> None:
    """Flip one scalar value in rows[index], leaving the key field alone (self-check aid)."""
    if not 0 <= index < len(rows):
        raise TableError(f"--corrupt {index} is outside the {len(rows)} rows read")
    record = rows[index]
    path = first_leaf_path(record)
    if path is None:
        record["corrupted"] = "corrupted"
        return
    node = record
    for kind, key in path[:-1]:
        node = node[key]
    kind, key = path[-1]
    value = node[key]
    if isinstance(value, str):
        node[key] = "corrupted:" + value
    elif isinstance(value, bool):
        node[key] = not value
    elif isinstance(value, int):
        node[key] = value + 1
    elif isinstance(value, float):
        node[key] = value + 1.0
    else:  # None
        node[key] = "corrupted-null"


def short(value: object) -> str:
    """One truncated line for a value, so a mismatch never dumps a whole field."""
    if value == "<missing>":
        return value
    if isinstance(value, str):
        text = repr(value)
    elif value is None or isinstance(value, (bool, int, float)):
        text = repr(value)
    else:
        text = json.dumps(value, ensure_ascii=False, sort_keys=True)
    if len(text) > MAX_VALUE_LEN:
        return f"{text[:MAX_VALUE_LEN]}...({len(text) - MAX_VALUE_LEN} more)"
    return text


def describe_key(key: object) -> str:
    if isinstance(key, str):
        return key
    field_name, value = key
    return f"{field_name}={short(value)}"


def report(save_name: str, table: str, result: TableDiff) -> None:
    status = "ok  " if result.ok() else "FAIL"
    print(
        f"{status} {table:<24} {save_name}  "
        f"({result.rows_compared} rows, {result.fields_compared} fields, "
        f"{result.mismatches} mismatches)"
    )
    if result.fields_not_compared:
        print(
            f"       not compared: {result.fields_not_compared} fields outside --only-fields "
            f"(partial coverage, not a pass for those fields)"
        )
    if result.only_rust:
        print(f"       only in Rust: {len(result.only_rust)} rows")
        for key, record in result.only_rust[:MAX_SAMPLE_ROWS]:
            print(f"         {describe_key(key)} {short(record)}")
    if result.only_fmsave:
        print(f"       only in fmsave: {len(result.only_fmsave)} rows")
        for key, record in result.only_fmsave[:MAX_SAMPLE_ROWS]:
            print(f"         {describe_key(key)} {short(record)}")
    for key, diffs in result.diffs[:MAX_DIFF_ROWS_SHOWN]:
        print(f"       row {describe_key(key)}: {len(diffs)} differing path(s)")
        for path, rust_value, fmsave_value in diffs:
            print(f"         {path}: rust={short(rust_value)} fmsave={short(fmsave_value)}")


def resolve_saves(args: argparse.Namespace) -> list[Path]:
    saves: list[Path] = list(args.saves)
    saves.extend(args.save_paths)
    if args.discover:
        saves.extend(discover())
    seen: set[Path] = set()
    unique: list[Path] = []
    for save in saves:
        resolved = save.resolve()
        if resolved not in seen:
            seen.add(resolved)
            unique.append(save)
    return unique


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("saves", nargs="*", type=Path, help="saves to compare, positionally")
    parser.add_argument("--save", dest="save_paths", action="append", type=Path, default=[],
                        help="a save to compare (repeatable)")
    parser.add_argument("--table", action="append", help="fmsave table name (repeatable)")
    parser.add_argument("--limit", type=int, help="compare only the first ROWS rows of each table")
    parser.add_argument("--discover", action="store_true",
                        help="check every save the container harness searches")
    parser.add_argument("--names", type=Path,
                        help="a database_id,name CSV, given to both readers as a competition "
                             "name map")
    parser.add_argument("--ordered", action="store_true",
                        help="compare rows in order without keeping entire exports in memory")
    parser.add_argument("--self-check", action="store_true",
                        help="run fmsave for the Rust side too, to prove the comparison logic")
    parser.add_argument("--corrupt", type=int,
                        help="with --self-check, flip one value in this row on the Rust side")
    parser.add_argument("--max-diffs", type=int, default=5,
                        help="first N differing field paths reported per row (default 5)")
    parser.add_argument("--only-fields", action="append", metavar="A.B",
                        help="compare only these dotted field paths (repeatable); the count of "
                             "fields left out is reported")
    args = parser.parse_args()

    if not args.table:
        parser.error("give at least one --table (for example --table clubs)")
    if args.corrupt is not None and not args.self_check:
        parser.error("--corrupt is only meaningful together with --self-check")
    if args.ordered and args.limit is not None and args.limit < 0:
        parser.error("--ordered requires a nonnegative --limit")
    saves = resolve_saves(args)
    if not saves:
        parser.error("give at least one save, --save PATH, or --discover")
    if not args.self_check and not FM.exists():
        raise SystemExit(f"{FM} is missing; run cargo build --release")

    ok = fail = 0
    for save in saves:
        if not save.is_file():
            print(f"FAIL {'-':<24} {save}: no such file")
            fail += 1
            continue
        for table in args.table:
            try:
                if args.ordered:
                    result = compare_ordered(save, table, args)
                else:
                    reference_rows = run_fmsave(save, table, args.limit, args.names)
                    rust_rows = run_rust(
                        save, table, args.limit, args.self_check, args.corrupt, args.names
                    )
                    result = compare_rows_sets(
                        reference_rows, rust_rows, args.max_diffs, args.only_fields
                    )
            except TableError as error:
                print(f"FAIL {table:<24} {save.name}: {error}")
                fail += 1
                continue
            report(save.name, table, result)
            ok += result.ok()
            fail += not result.ok()

    total = ok + fail
    print(f"\n{ok} of {total} table comparisons agree with fmsave across {len(saves)} save(s)")
    return 1 if fail else 0


if __name__ == "__main__":
    sys.exit(main())
