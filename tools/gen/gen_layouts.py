#!/usr/bin/env python3
"""Generate crates/fm-core/src/save/layouts.rs from the fmsave layout tables.

fmsave (MIT) is the reference decoder: its layout tables hold every byte offset, marker,
count and range its readers use, declared per game build. This script imports those tables
from the scout virtualenv, walks every layout dataclass instance registered for FM26 and
FM27, and emits them as Rust constants, so the two decoders share one source of data and
the Rust side can be checked against the Python side value by value.

    tools/gen/gen_layouts.py           # (re)generate the Rust file
    tools/gen/gen_layouts.py --check   # exit 1 when the file is not up to date
    tools/gen/gen_layouts.py --verify  # regenerate, compile, and compare every constant with
                                   # the Python object it came from

The virtualenv is FM27_SCOUT_VENV when set, otherwise the scout venv beside the test saves.
"""

from __future__ import annotations

import argparse
import dataclasses
import importlib.metadata
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

import measured_layouts

ROOT = Path(__file__).resolve().parent.parent.parent
OUT = ROOT / "crates" / "fm-core" / "src" / "save" / "layouts.rs"
SCOUT = Path(os.environ.get("FM27_SCOUT", Path.home() / "Games" / "FM27-test" / "scout"))
VENV_PYTHON = Path(os.environ.get("FM27_SCOUT_VENV", SCOUT / ".venv" / "bin" / "python"))


def load_fmsave():
    """Import fmsave._layouts, from the scout venv when this interpreter cannot see it."""

    def site_packages() -> str:
        code = (
            "import sysconfig, site; "
            "print('\\n'.join(sorted(set(site.getsitepackages() "
            "+ [sysconfig.get_paths()['purelib']]))))"
        )
        result = subprocess.run(
            [str(VENV_PYTHON), "-c", code], capture_output=True, text=True, check=True
        )
        return result.stdout

    try:
        import fmsave._layouts as layouts  # noqa: F401
    except Exception:
        for path in reversed(site_packages().splitlines()):
            sys.path.insert(0, path)
        try:
            import fmsave._layouts as layouts  # noqa: F401
        except Exception as exc:
            raise SystemExit(
                f"cannot import fmsave ({exc}); run this script with {VENV_PYTHON}"
            ) from exc
    return layouts


# The builds measured here but not released in `fmsave`, one module each, beside this script.
# `measured_layouts` is the one code path that installs them, here and in the harnesses.
LOCAL_LAYOUTS_DIRECTORY = Path(__file__).resolve().parent / "layouts"
LAYOUTS = load_fmsave()
MEASURED_BUILDS = measured_layouts.install(LAYOUTS, LOCAL_LAYOUTS_DIRECTORY)

# Every field annotation the layout dataclasses use, mapped to the Rust type it becomes,
# whether that type is Copy, and the kind tag shared by the Rust literal renderer and the
# verify encoder. The script fails loudly on anything not listed rather than guessing.
# Python ints are i64 everywhere: offsets are negative and exactness matters more than width.
FIELD_TYPES = {
    "int": ("i64", True, "i64"),
    "bool": ("bool", True, "bool"),
    "str": ("&'static str", True, "str"),
    "bytes": ("&'static [u8]", False, "bytes"),
    "int | None": ("Option<i64>", True, "opt_i64"),
    # The one frozenset is an unordered set of ints; emitted sorted, which loses nothing.
    "frozenset[int]": ("&'static [i64]", False, "slice_i64"),
    # Python: tuple[float | None, float | None]. The values are a mix of ints and floats;
    # the ints convert to f64 exactly (all far below 2^53) and --verify compares bit
    # patterns, so nothing is rounded away.
    "BoundPair": ("(Option<f64>, Option<f64>)", True, "pair2_opt_f64"),
    "tuple[int, ...]": ("&'static [i64]", False, "slice_i64"),
    "tuple[str, ...]": ("&'static [&'static str]", False, "slice_str"),
    "tuple[bytes, ...]": ("&'static [&'static [u8]]", False, "slice_bytes"),
    "tuple[int, int]": ("(i64, i64)", True, "pair2_i64"),
    "tuple[int, int, int]": ("(i64, i64, i64)", True, "pair3_i64"),
    "tuple[int, int, int, int, int]": ("(i64, i64, i64, i64, i64)", True, "pair5_i64"),
    "tuple[tuple[int, int], ...]": ("&'static [(i64, i64)]", False, "slice_pair2_i64"),
    "tuple[tuple[int, str], ...]": (
        "&'static [(i64, &'static str)]",
        False,
        "slice_pair2_i64_str",
    ),
    "tuple[tuple[int, bytes], ...]": (
        "&'static [(i64, &'static [u8])]",
        False,
        "slice_pair2_i64_bytes",
    ),
    "tuple[tuple[str, int], ...]": (
        "&'static [(&'static str, i64)]",
        False,
        "slice_pair2_str_i64",
    ),
    "tuple[tuple[str, int, int], ...]": (
        "&'static [(&'static str, i64, i64)]",
        False,
        "slice_triple_str_i64_i64",
    ),
    "tuple[tuple[str, int, str, int], ...]": (
        "&'static [(&'static str, i64, &'static str, i64)]",
        False,
        "slice_quad_str_i64_str_i64",
    ),
    "tuple[RecordStep, ...]": ("&'static [RecordStep]", False, "slice_record_step"),
    "MatchCacheLayout | None": ("Option<MatchCacheLayout>", False, "opt_match_cache"),
}

RUST_KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
    "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
    "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn",
}


def is_layout_instance(value) -> bool:
    return (
        dataclasses.is_dataclass(value)
        and not isinstance(value, type)
        and type(value).__name__ != "LayoutEntry"
    )


def build_tag(build: str) -> str:
    """A short identifier for a build, for name collisions: 26.1.0+2245540 -> 26_1_0."""
    return build.split("+")[0].replace(".", "_")


def first_paragraph(text: str | None) -> str:
    if not text:
        return ""
    return " ".join(line.strip() for line in text.split("\n\n")[0].splitlines() if line.strip())


class Constant:
    """One emitted Rust constant: a layout instance plus its registration rows."""

    def __init__(self, group: str, name: str, obj, registrations: list, alias_of: str | None):
        self.group = group
        self.name = name
        self.obj = obj
        self.cls = type(obj).__name__
        self.registrations = registrations  # (build, region, schema) rows
        self.alias_of = alias_of  # "fm26::NAME" when this constant re-uses another's instance


def pick_name(names: list[str]) -> str:
    """The module-level name for an object: public, unprefixed, then alphabetical."""
    public = [n for n in names if not n.startswith("_")]
    plain = [n for n in public if not n.startswith("FM26_")] or public
    return sorted(plain)[0]


def derived_name(parent: Constant, field: str, taken: set[str]) -> str:
    """A name for a nested layout without a module-level one of its own.

    The only nested layout today is `MATCH_RECORDS.cache_layout`, which becomes
    `MATCH_CACHE`: the parent's first word plus the field name, any `_layout` suffix
    dropped. Falls back to the full parent name on a collision.
    """
    head = parent.name.split("_")[0]
    field_word = field.upper()
    if field_word.endswith("_LAYOUT"):
        field_word = field_word[: -len("_LAYOUT")]
    candidate = f"{head}_{field_word}"
    if candidate not in taken:
        return candidate
    return f"{parent.name}_{field_word}"


def collect(obj, group: str, entry, mod_names: dict, constants: dict, seen: dict,
            parent: Constant | None, field: str | None, path: str):
    """Walk one layout instance and register every distinct object as a constant.

    RecordStep instances are value rows rather than tables and have no module-level name,
    so they are inlined wherever they appear instead of becoming constants.
    """
    if type(obj).__name__ == "RecordStep":
        return
    if not is_layout_instance(obj):
        if isinstance(obj, (tuple, frozenset)):
            for item in obj:
                collect(item, group, None, mod_names, constants, seen,
                        parent, field, path)
        return
    if id(obj) in seen:
        owner_group, owner_name = seen[id(obj)]
        if owner_group == group:
            # The same instance registered twice inside one build: one constant, two rows.
            constants[owner_name].registrations.append(entry)
            return
        # An instance shared across editions, e.g. the FM27 module importing FM26 tables.
        # A second build of the same edition registering it again joins the alias the first
        # build's module already made, so one instance stays one constant per edition.
        for constant in constants.values():
            if constant.alias_of == f"{owner_group}::{owner_name}":
                constant.registrations.append(entry)
                return
        names = mod_names.get(id(obj), [])
        if not names:
            raise SystemExit(f"{path}: instance shared across builds has no name here")
        name = pick_name(names)
        if name in constants:
            raise SystemExit(f"{path}: name collision for shared instance {name}")
        constants[name] = Constant(group, name, obj, [entry],
                                   alias_of=f"{owner_group}::{owner_name}")
        return
    names = mod_names.get(id(obj), [])
    if entry is None and not names:
        if parent is None or field is None:
            raise SystemExit(f"{path}: nested instance with no owner")
        name = derived_name(parent, field, set(constants))
    else:
        if not names:
            raise SystemExit(f"{path}: registered instance has no module-level name")
        name = pick_name(names)
    # A measured module imported by a second build can be evaluated twice.
    # Reuse an equal, identically named layout, not a second copy of its offsets.
    if entry is not None and name in constants and constants[name].obj == obj:
        constants[name].registrations.append(entry)
        seen[id(obj)] = (group, name)
        return
    if name in constants:
        if entry is None:
            raise SystemExit(f"{path}: name collision at {name}")
        name = f"{name}_{build_tag(entry[0])}"
    if name in constants:
        raise SystemExit(f"{path}: name collision at {name}")
    constants[name] = Constant(group, name, obj, [entry] if entry is not None else [], None)
    seen[id(obj)] = (group, name)
    for f in dataclasses.fields(type(obj)):
        collect(getattr(obj, f.name), group, None, mod_names, constants, seen,
                constants[name], f.name, f"{path}.{f.name}")


def build_model():
    """Walk every module fmsave registers and return the constant tables per edition."""
    from fmsave._layouts import _build_modules

    constants: dict[str, dict[str, Constant]] = {"fm26": {}, "fm27": {}}
    seen: dict[int, tuple[str, str]] = {}
    stats: list[tuple[str, str, int]] = []
    for mod in _build_modules():
        group = "fm27" if mod.BUILD.startswith("27.") else "fm26"
        stats.append((mod.BUILD, group, len(mod.LAYOUTS)))
        mod_names: dict[int, list[str]] = {}
        for name, value in sorted(vars(mod).items()):
            if is_layout_instance(value):
                mod_names.setdefault(id(value), []).append(name)
        for entry in mod.LAYOUTS:
            if not is_layout_instance(entry.layout):
                raise SystemExit(
                    f"{mod.BUILD}: entry {entry.region!r} holds a non-layout object"
                )
            collect(entry.layout, group, (mod.BUILD, entry.region, entry.schema),
                    mod_names, constants[group], seen, None, None,
                    f"{mod.BUILD}:{entry.region}")
    return constants, stats, seen


# --- Rust source emission ---------------------------------------------------------------


def rust_string(text: str) -> str:
    """A Rust string literal for `text`, escaping everything Rust and JSON agree on."""
    out = ['"']
    for char in text:
        code = ord(char)
        if char == "\\":
            out.append("\\\\")
        elif char == '"':
            out.append('\\"')
        elif char == "\n":
            out.append("\\n")
        elif char == "\r":
            out.append("\\r")
        elif char == "\t":
            out.append("\\t")
        elif code < 0x20 or code == 0x7F:
            out.append(f"\\x{code:02x}")
        else:
            out.append(char)
    out.append('"')
    return "".join(out)


def rust_bytes(data: bytes) -> str:
    out = ['b"']
    for byte in data:
        if byte == 0x5C:
            out.append("\\\\")
        elif byte == 0x22:
            out.append('\\"')
        elif 0x20 <= byte <= 0x7E:
            out.append(chr(byte))
        else:
            out.append(f"\\x{byte:02x}")
    out.append('"')
    return "".join(out)


def float_literal(value) -> str:
    """A Rust f64 literal for a Python int or float. Ints convert exactly."""
    if type(value) is int:
        return repr(float(value))
    return repr(value)


def f64_bits(value) -> str:
    """The 64-bit IEEE 754 pattern, the one form Rust and Python can both emit exactly."""
    return f"bits:{int.from_bytes(struct.pack('<d', float(value)), 'little'):016x}"


def kind_for(field) -> str:
    annotation = str(field.type)
    if annotation not in FIELD_TYPES:
        raise SystemExit(
            f"{field.name}: unknown annotation {annotation!r}; "
            "extend FIELD_TYPES rather than guessing"
        )
    return FIELD_TYPES[annotation][2]


def render_value(value, kind: str, group: str, seen: dict, path: str) -> str:
    """Render one Python value as a Rust literal, per its field's kind tag."""
    if kind == "i64":
        return str(value)
    if kind == "bool":
        return "true" if value else "false"
    if kind == "str":
        return rust_string(value)
    if kind == "bytes":
        return rust_bytes(value)
    if kind == "opt_i64":
        return "None" if value is None else f"Some({value})"
    if kind == "slice_i64":
        items = sorted(value) if type(value) is frozenset else value
        return "&[" + ", ".join(str(x) for x in items) + "]"
    if kind == "slice_str":
        return "&[" + ", ".join(rust_string(x) for x in value) + "]"
    if kind == "slice_bytes":
        return "&[" + ", ".join(rust_bytes(x) for x in value) + "]"
    if kind == "pair2_i64":
        return f"({value[0]}, {value[1]})"
    if kind == "pair3_i64":
        return f"({value[0]}, {value[1]}, {value[2]})"
    if kind == "pair5_i64":
        return f"({value[0]}, {value[1]}, {value[2]}, {value[3]}, {value[4]})"
    if kind == "pair2_opt_f64":
        return "(" + ", ".join(
            "None" if x is None else f"Some({float_literal(x)})" for x in value
        ) + ")"
    if kind == "slice_pair2_i64":
        return "&[" + ", ".join(f"({a}, {b})" for a, b in value) + "]"
    if kind == "slice_pair2_i64_str":
        return "&[" + ", ".join(f"({a}, {rust_string(b)})" for a, b in value) + "]"
    if kind == "slice_pair2_i64_bytes":
        return "&[" + ", ".join(f"({a}, {rust_bytes(b)})" for a, b in value) + "]"
    if kind == "slice_pair2_str_i64":
        return "&[" + ", ".join(f"({rust_string(a)}, {b})" for a, b in value) + "]"
    if kind == "slice_triple_str_i64_i64":
        return "&[" + ", ".join(
            f"({rust_string(a)}, {b}, {c})" for a, b, c in value
        ) + "]"
    if kind == "slice_quad_str_i64_str_i64":
        return "&[" + ", ".join(
            f"({rust_string(a)}, {b}, {rust_string(c)}, {d})" for a, b, c, d in value
        ) + "]"
    if kind == "slice_record_step":
        return "&[" + ", ".join(
            render_struct(x, "RecordStep", group, seen) for x in value
        ) + "]"
    if kind == "opt_match_cache":
        if value is None:
            return "None"
        if id(value) in seen:
            owner_group, owner_name = seen[id(value)]
            name = owner_name if owner_group == group else f"super::{owner_group}::{owner_name}"
            return f"Some({name})"
        return f"Some({render_struct(value, 'MatchCacheLayout', group, seen)})"
    raise SystemExit(f"{path}: unhandled kind {kind!r}")


def render_struct(obj, cls_name: str, group: str, seen: dict) -> str:
    parts = []
    for f in dataclasses.fields(type(obj)):
        if f.name in RUST_KEYWORDS:
            raise SystemExit(f"{cls_name}.{f.name} is a Rust keyword")
        value = getattr(obj, f.name)
        parts.append(f"{f.name}: {render_value(value, kind_for(f), group, seen, f.name)}")
    return f"{cls_name} {{ " + ", ".join(parts) + " }"


def check_value_fits(value, field, path: str):
    """Fail loudly when a value does not fit the Rust type its annotation selects."""
    kind = kind_for(field)
    ok = True
    if kind in ("i64",):
        ok = type(value) is int and not isinstance(value, bool)
    elif kind in ("pair2_i64", "pair3_i64", "pair5_i64"):
        ok = type(value) is tuple and all(
            type(x) is int and not isinstance(x, bool) for x in value
        )
    elif kind == "opt_i64":
        ok = value is None or (type(value) is int and not isinstance(value, bool))
    elif kind == "bool":
        ok = type(value) is bool
    elif kind == "str":
        ok = type(value) is str
    elif kind == "bytes":
        ok = type(value) is bytes
    elif kind == "slice_i64":
        items = sorted(value) if type(value) is frozenset else value
        ok = type(value) in (tuple, frozenset) and all(
            type(x) is int and not isinstance(x, bool) for x in items
        )
    elif kind == "slice_str":
        ok = type(value) is tuple and all(type(x) is str for x in value)
    elif kind == "slice_bytes":
        ok = type(value) is tuple and all(type(x) is bytes for x in value)
    elif kind == "pair2_opt_f64":
        ok = type(value) is tuple and len(value) == 2 and all(
            x is None
            or type(x) is float
            or (type(x) is int and not isinstance(x, bool) and x == float(x))
            for x in value
        )
    elif kind == "slice_pair2_i64":
        ok = type(value) is tuple and all(
            type(x) is tuple and len(x) == 2
            and all(type(y) is int and not isinstance(y, bool) for y in x)
            for x in value
        )
    elif kind == "slice_pair2_i64_str":
        ok = type(value) is tuple and all(
            type(x) is tuple and len(x) == 2
            and type(x[0]) is int and not isinstance(x[0], bool) and type(x[1]) is str
            for x in value
        )
    elif kind == "slice_pair2_i64_bytes":
        ok = type(value) is tuple and all(
            type(x) is tuple and len(x) == 2
            and type(x[0]) is int and not isinstance(x[0], bool) and type(x[1]) is bytes
            for x in value
        )
    elif kind == "slice_pair2_str_i64":
        ok = type(value) is tuple and all(
            type(x) is tuple and len(x) == 2
            and type(x[0]) is str
            and type(x[1]) is int and not isinstance(x[1], bool)
            for x in value
        )
    elif kind == "slice_triple_str_i64_i64":
        ok = type(value) is tuple and all(
            type(x) is tuple and len(x) == 3
            and type(x[0]) is str
            and all(type(y) is int and not isinstance(y, bool) for y in x[1:])
            for x in value
        )
    elif kind == "slice_quad_str_i64_str_i64":
        ok = type(value) is tuple and all(
            type(x) is tuple and len(x) == 4
            and type(x[0]) is str and type(x[2]) is str
            and all(type(y) is int and not isinstance(y, bool) for y in (x[1], x[3]))
            for x in value
        )
    elif kind == "slice_record_step":
        ok = type(value) is tuple and all(type(x).__name__ == "RecordStep" for x in value)
    elif kind == "opt_match_cache":
        ok = value is None or type(value).__name__ == "MatchCacheLayout"
    if not ok:
        raise SystemExit(f"{path}: {value!r} does not fit {field.type!r}")


def struct_source(cls) -> list[str]:
    name = cls.__name__
    doc = first_paragraph(cls.__doc__)
    lines = []
    if doc:
        lines.append(f"/// {doc}")
    fields = dataclasses.fields(cls)
    if any(f.name in RUST_KEYWORDS for f in fields):
        raise SystemExit(f"{name}: a field name is a Rust keyword")
    all_copy = all(FIELD_TYPES[str(f.type)][1] for f in fields)
    lines.append(f"#[derive(Debug, Clone, Copy)]" if all_copy else "#[derive(Debug, Clone)]")
    lines.append(f"pub struct {name} {{")
    for f in fields:
        rust_type = FIELD_TYPES[str(f.type)][0]
        if str(f.type) == "frozenset[int]":
            lines.append("    /// The Python frozenset, emitted sorted; order is not data.")
        if str(f.type) == "BoundPair":
            lines.append("    /// Each side an optional f64; whole ints are stored exactly.")
        lines.append(f"    pub {f.name}: {rust_type},")
    lines.append("}")
    lines.append("")
    return lines


def constant_source(const: Constant) -> list[str]:
    lines = []
    if const.alias_of:
        lines.append(f"/// The same layout instance as [`super::{const.alias_of}`],")
        lines.append("/// registered again for this build.")
        build, region, schema = const.registrations[0]
        lines.append(f"/// Registered for build `{build}`: region `{region}`"
                     + (f", schema {schema}." if schema is not None else ", no schema."))
        lines.append(f"pub const {const.name}: {const.cls} = super::{const.alias_of};")
        lines.append("")
        return lines
    for build, region, schema in const.registrations:
        lines.append(f"/// Registered for build `{build}`: region `{region}`"
                     + (f", schema {schema}." if schema is not None else ", no schema."))
    if const.name == "GAME_INFO_26_1_0":
        lines.append("/// Build 26.1.0+2245540 is not in `KNOWN_BUILDS`: only `game_info` has a")
        lines.append("/// layout of its own, every other region borrows the 26.3.2 fallbacks,")
        lines.append("/// and readers check their results.")
    if const.name == "MATCH_CACHE" and not const.registrations:
        lines.append("/// The match-cache layout nested inside `MATCH_RECORDS`; no region of")
        lines.append("/// its own.")
    if const.name == "NATION_BOUNDS":
        lines.append("/// The FM26 gate bounds with the floors this build's early-season careers")
        lines.append("/// were measured against.")
    rendered = render_struct(const.obj, const.cls, const.group, const.group_seen)
    lines.append(f"pub const {const.name}: {const.cls} = {rendered};")
    lines.append("")
    return lines


def generate_rust(constants, seen) -> str:
    version = importlib.metadata.version("fmsave")
    classes = {type(c.obj) for group in constants.values() for c in group.values()
               if c.alias_of is None}
    classes.add(LAYOUTS.RecordStep)
    classes.add(LAYOUTS.MatchCacheLayout)
    for group in constants.values():
        for const in group.values():
            const.group_seen = seen  # nested references resolve by object identity

    lines = [
        "//! Layout tables for Football Manager save decoding, generated from `fmsave`.",
        "//!",
        f"//! This file is generated by `tools/gen/gen_layouts.py` from the layout tables of",
        f"//! `fmsave` {version} (MIT), the reference decoder this project is checked against,",
        "//! and must not be edited by hand. Re-run the generator and rebuild instead:",
        "//!",
        "//! ```text",
        "//! python3 tools/gen/gen_layouts.py",
        "//! cargo build --release",
        "//! ```",
        "//!",
        "//! `python3 tools/gen/gen_layouts.py --verify` regenerates this file, compiles it, and",
        "//! checks every constant against the Python object it was generated from, including",
        "//! the exact 64-bit pattern of every float.",
        "//!",
        "//! Translation rules, chosen so every value stays identical to Python rather than",
        "//! idiomatic:",
        "//! - Python `int` becomes `i64` everywhere, byte-shaped values included: offsets are",
        "//!   negative and exactness matters more than width.",
        "//! - `bytes` becomes `&[u8]`, `str` becomes `&str`, `tuple[T, ...]` becomes `&[T]`,",
        "//!   fixed-size tuples stay tuples, `int | None` becomes `Option<i64>`.",
        "//! - The `frozenset[int]` in `StaffLayout` becomes a sorted `&[i64]`; membership",
        "//!   order is not part of the data.",
        "//! - `GateBounds` `BoundPair`s become `(Option<f64>, Option<f64>)`. The Python values",
        "//!   are a mix of ints and floats; the ints convert to f64 exactly (all are far",
        "//!   below 2^53) and `--verify` compares bit patterns, so nothing is rounded away.",
        "//! - Structs derive `Copy` only when every field type is `Copy`; a struct with a",
        "//!   slice or byte field derives `Clone` alone.",
        "//! - The `LayoutEntry` registration rows are not layouts themselves: each constant",
        "//!   carries its region, schema and build as doc comments.",
        "//!",
    ]
    for cls in sorted(classes, key=lambda c: c.__name__):
        lines.extend(struct_source(cls))
    lines.append("/// Layouts for FM26: build 26.3.2+2329565, the final FM26 update, plus the")
    lines.append("/// one layout 26.1.0+2245540 has of its own.")
    lines.append("pub mod fm26 {")
    lines.append("    use super::*;")
    for name in sorted(constants["fm26"]):
        for line in constant_source(constants["fm26"][name]):
            lines.append(f"    {line}" if line else "")
    lines.append("}")
    lines.append("")
    lines.append("/// FM27 read layouts: 27.0.0, 27.1.1, 27.2.0 and 27.2.1. See the exact builds below.")
    lines.append("/// Structural measurements do not certify in-game values or save edits.")
    lines.append("/// Never borrow a layout from another game edition.")
    lines.append("pub mod fm27 {")
    lines.append("    use super::*;")
    for name in sorted(constants["fm27"]):
        for line in constant_source(constants["fm27"][name]):
            lines.append(f"    {line}" if line else "")
    lines.append("}")
    return "\n".join(lines) + "\n"


# --- verification -----------------------------------------------------------------------

ENCODERS = {
    "i64": "enc_i64",
    "bool": "enc_bool",
    "str": "enc_str",
    "bytes": "enc_bytes",
    "opt_i64": "enc_opt_i64",
    "slice_i64": "enc_slice_i64",
    "slice_str": "enc_slice_str",
    "slice_bytes": "enc_slice_bytes",
    "pair2_i64": "enc_pair2_i64",
    "pair3_i64": "enc_pair3_i64",
    "pair5_i64": "enc_pair5_i64",
    "pair2_opt_f64": "enc_pair2_opt_f64",
    "slice_pair2_i64": "enc_slice_pair2_i64",
    "slice_pair2_i64_str": "enc_slice_pair2_i64_str",
    "slice_pair2_i64_bytes": "enc_slice_pair2_i64_bytes",
    "slice_pair2_str_i64": "enc_slice_pair2_str_i64",
    "slice_triple_str_i64_i64": "enc_slice_triple_str_i64_i64",
    "slice_quad_str_i64_str_i64": "enc_slice_quad_str_i64_str_i64",
    "slice_record_step": "enc_slice_record_step",
    "opt_match_cache": "enc_opt_match_cache",
}

ENCODER_BODIES = {
    "enc_i64": "out.push_str(&v.to_string());",
    "enc_bool": 'out.push_str(if v { "true" } else { "false" });',
    "enc_str": "jstr(v, out);",
    "enc_bytes": ("out.push('['); for (i, b) in v.iter().enumerate() {"
                  " if i > 0 { out.push(','); } enc_i64(i64::from(*b), out); } out.push(']');"),
    "enc_opt_i64": 'match v { None => out.push_str("null"), Some(x) => enc_i64(x, out) }',
    "enc_opt_f64": 'match v { None => out.push_str("null"), Some(x) => enc_f64(x, out) }',
    "enc_pair2_opt_f64": ("out.push('['); enc_opt_f64(v.0, out); out.push(',');"
                          " enc_opt_f64(v.1, out); out.push(']');"),
    "enc_pair2_i64": ("out.push('['); enc_i64(v.0, out); out.push(',');"
                      " enc_i64(v.1, out); out.push(']');"),
    "enc_pair3_i64": ("out.push('['); enc_i64(v.0, out); out.push(',');"
                      " enc_i64(v.1, out); out.push(','); enc_i64(v.2, out); out.push(']');"),
    "enc_pair5_i64": ("out.push('['); enc_i64(v.0, out); out.push(','); enc_i64(v.1, out);"
                      " out.push(','); enc_i64(v.2, out); out.push(','); enc_i64(v.3, out);"
                      " out.push(','); enc_i64(v.4, out); out.push(']');"),
    "enc_slice_i64": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                      " if i > 0 { out.push(','); } enc_i64(*x, out); } out.push(']');"),
    "enc_slice_str": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                      " if i > 0 { out.push(','); } enc_str(x, out); } out.push(']');"),
    "enc_slice_bytes": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                        " if i > 0 { out.push(','); } enc_bytes(x, out); } out.push(']');"),
    "enc_slice_pair2_i64": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                            " if i > 0 { out.push(','); } enc_pair2_i64(*x, out); }"
                            " out.push(']');"),
    "enc_slice_pair2_i64_str": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                                " if i > 0 { out.push(','); } enc_pair2_i64_str(*x, out); }"
                                " out.push(']');"),
    "enc_slice_pair2_i64_bytes": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                                  " if i > 0 { out.push(','); } enc_pair2_i64_bytes(*x, out); }"
                                  " out.push(']');"),
    "enc_slice_pair2_str_i64": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                                " if i > 0 { out.push(','); } enc_pair2_str_i64(*x, out); }"
                                " out.push(']');"),
    "enc_slice_triple_str_i64_i64": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                                     " if i > 0 { out.push(','); }"
                                     " enc_triple_str_i64_i64(*x, out); } out.push(']');"),
    "enc_slice_quad_str_i64_str_i64": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                                       " if i > 0 { out.push(','); }"
                                       " enc_quad_str_i64_str_i64(*x, out); } out.push(']');"),
    "enc_slice_record_step": ("out.push('['); for (i, x) in v.iter().enumerate() {"
                              " if i > 0 { out.push(','); } enc_record_step(x, out); }"
                              " out.push(']');"),
    "enc_opt_match_cache": ("match v { None => out.push_str(\"null\"),"
                          " Some(x) => enc_match_cache_layout(x, out) }"),
}

ENCODER_PARAMS = {
    "enc_i64": "i64",
    "enc_bool": "bool",
    "enc_str": "&str",
    "enc_bytes": "&[u8]",
    "enc_opt_i64": "Option<i64>",
    "enc_opt_f64": "Option<f64>",
    "enc_pair2_opt_f64": "(Option<f64>, Option<f64>)",
    "enc_pair2_i64": "(i64, i64)",
    "enc_pair3_i64": "(i64, i64, i64)",
    "enc_pair5_i64": "(i64, i64, i64, i64, i64)",
    "enc_slice_i64": "&[i64]",
    "enc_slice_str": "&[&str]",
    "enc_slice_bytes": "&[&[u8]]",
    "enc_slice_pair2_i64": "&[(i64, i64)]",
    "enc_slice_pair2_i64_str": "&[(i64, &str)]",
    "enc_slice_pair2_i64_bytes": "&[(i64, &[u8])]",
    "enc_slice_pair2_str_i64": "&[(&str, i64)]",
    "enc_slice_triple_str_i64_i64": "&[(&str, i64, i64)]",
    "enc_slice_quad_str_i64_str_i64": "&[(&str, i64, &str, i64)]",
    "enc_slice_record_step": "&[layouts::RecordStep]",
    "enc_opt_match_cache": "&Option<layouts::MatchCacheLayout>",
}

TUPLE_ENCODER_SOURCES = [
    "fn enc_f64(v: f64, out: &mut String) {",
    '    out.push_str(&format!("\\"bits:{:016x}\\"", v.to_bits()));',
    "}",
    "fn enc_pair2_i64_str(v: (i64, &str), out: &mut String) {",
    "    out.push('['); enc_i64(v.0, out); out.push(','); enc_str(v.1, out); out.push(']');",
    "}",
    "fn enc_pair2_i64_bytes(v: (i64, &[u8]), out: &mut String) {",
    "    out.push('['); enc_i64(v.0, out); out.push(','); enc_bytes(v.1, out);",
    "    out.push(']');",
    "}",
    "fn enc_pair2_str_i64(v: (&str, i64), out: &mut String) {",
    "    out.push('['); enc_str(v.0, out); out.push(','); enc_i64(v.1, out); out.push(']');",
    "}",
    "fn enc_triple_str_i64_i64(v: (&str, i64, i64), out: &mut String) {",
    "    out.push('['); enc_str(v.0, out); out.push(','); enc_i64(v.1, out);",
    "    out.push(','); enc_i64(v.2, out); out.push(']');",
    "}",
    "fn enc_quad_str_i64_str_i64(v: (&str, i64, &str, i64), out: &mut String) {",
    "    out.push('['); enc_str(v.0, out); out.push(','); enc_i64(v.1, out);",
    "    out.push(','); enc_str(v.2, out); out.push(','); enc_i64(v.3, out);",
    "    out.push(']');",
    "}",
]


def snake_of(name: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def struct_encoder(cls) -> str:
    name = cls.__name__
    lines = [
        f"fn enc_{snake_of(name)}(v: &layouts::{name}, out: &mut String) {{",
        "    out.push('{');",
        "    let mut first = true;",
    ]
    for f in dataclasses.fields(cls):
        arg = f"&v.{f.name}" if kind_for(f) == "opt_match_cache" else f"v.{f.name}"
        lines.append(f"    field({rust_string(f.name)}, &mut first, out);")
        lines.append(f"    {ENCODERS[kind_for(f)]}({arg}, out);")
    lines.append("    out.push('}');")
    lines.append("}")
    return "\n".join(lines)


def verify_program(constants, layout_path: Path) -> str:
    """A throwaway Rust program that encodes every constant as JSON, for comparison."""
    lines = [
        "// Throwaway verification program generated by tools/gen/gen_layouts.py --verify.",
        "#![allow(dead_code)]",
        "mod layouts {",
        f'    include!(r#"{layout_path.as_posix()}"#);',
        "}",
        "",
        "fn jstr(s: &str, out: &mut String) {",
        "    out.push('\"');",
        "    for c in s.chars() {",
        "        match c {",
        "            '\"' => out.push_str(\"\\\\\\\"\"),",
        "            '\\\\' => out.push_str(\"\\\\\\\\\"),",
        "            '\\n' => out.push_str(\"\\\\n\"),",
        "            '\\r' => out.push_str(\"\\\\r\"),",
        "            '\\t' => out.push_str(\"\\\\t\"),",
        "            '\\u{8}' => out.push_str(\"\\\\b\"),",
        "            '\\u{c}' => out.push_str(\"\\\\f\"),",
        "            c if (c as u32) < 0x20 => out.push_str(&format!(\"\\\\u{:04x}\", c as u32)),",
        "            c => out.push(c),",
        "        }",
        "    }",
        "    out.push('\"');",
        "}",
        "fn field(name: &str, first: &mut bool, out: &mut String) {",
        "    if !*first { out.push(','); }",
        "    *first = false;",
        "    jstr(name, out);",
        "    out.push(':');",
        "}",
    ]
    for name, body in ENCODER_BODIES.items():
        lines.append(f"fn {name}(v: {ENCODER_PARAMS[name]}, out: &mut String) {{ {body} }}")
    lines.extend(TUPLE_ENCODER_SOURCES)
    for cls in sorted({type(c.obj) for group in constants.values() for c in group.values()
                       if c.alias_of is None} | {LAYOUTS.RecordStep, LAYOUTS.MatchCacheLayout},
                      key=lambda c: c.__name__):
        lines.append(struct_encoder(cls))
        lines.append("")
    lines.append("fn main() {")
    lines.append("    let mut out = String::new();")
    head = '{"counts":{"fm26":%d,"fm27":%d},"names":{"fm26":[' % (
        len(constants["fm26"]), len(constants["fm27"])
    )
    names26 = ",".join(f'"{n}"' for n in sorted(constants["fm26"]))
    names27 = ",".join(f'"{n}"' for n in sorted(constants["fm27"]))
    head += f"{names26}],\"fm27\":[{names27}]}},\"values\":{{"
    lines.append(f"    out.push_str({rust_string(head)});")
    for group in ("fm26", "fm27"):
        for name in sorted(constants[group]):
            const = constants[group][name]
            lines.append(f"    out.push_str({rust_string(f'\"{group}.{name}\":')});")
            lines.append(f"    enc_{snake_of(const.cls)}(&layouts::{group}::{name}, &mut out);")
            lines.append("    out.push(',');")
    lines.append("    out.pop();")
    lines.append("    out.push_str(\"}}\");")
    lines.append('    println!("{}", out);')
    lines.append("}")
    return "\n".join(lines) + "\n"


def canonical(obj) -> dict:
    """One layout object as JSON-compatible data, the form Rust re-derives independently."""
    return {f.name: canonical_value(getattr(obj, f.name), kind_for(f), f.name)
            for f in dataclasses.fields(type(obj))}


def canonical_value(value, kind: str, path: str):
    if kind == "i64":
        return value
    if kind == "bool":
        return value
    if kind == "str":
        return value
    if kind == "bytes":
        return list(value)
    if kind == "opt_i64":
        return None if value is None else value
    if kind == "slice_i64":
        items = sorted(value) if type(value) is frozenset else value
        return list(items)
    if kind == "slice_str":
        return list(value)
    if kind == "slice_bytes":
        return [list(x) for x in value]
    if kind == "pair2_i64":
        return [value[0], value[1]]
    if kind == "pair3_i64":
        return list(value)
    if kind == "pair5_i64":
        return list(value)
    if kind == "pair2_opt_f64":
        return [None if x is None else f64_bits(x) for x in value]
    if kind == "slice_pair2_i64":
        return [[a, b] for a, b in value]
    if kind == "slice_pair2_i64_str":
        return [[a, b] for a, b in value]
    if kind == "slice_pair2_i64_bytes":
        return [[a, list(b)] for a, b in value]
    if kind == "slice_pair2_str_i64":
        return [[a, b] for a, b in value]
    if kind == "slice_triple_str_i64_i64":
        return [list(x) for x in value]
    if kind == "slice_quad_str_i64_str_i64":
        return [list(x) for x in value]
    if kind == "slice_record_step":
        return [canonical(x) for x in value]
    if kind == "opt_match_cache":
        return None if value is None else canonical(value)
    raise SystemExit(f"{path}: unhandled kind {kind!r}")


def diff(reference, actual, path: str, mismatches: list):
    if type(reference) is not type(actual):
        mismatches.append(f"{path}: {reference!r} != {actual!r}")
        return
    if isinstance(reference, dict):
        if set(reference) != set(actual):
            mismatches.append(f"{path}: keys differ")
            return
        for key in reference:
            diff(reference[key], actual[key], f"{path}.{key}", mismatches)
    elif isinstance(reference, list):
        if len(reference) != len(actual):
            mismatches.append(f"{path}: length {len(reference)} != {len(actual)}")
            return
        for i, (a, b) in enumerate(zip(reference, actual)):
            diff(a, b, f"{path}[{i}]", mismatches)
    elif reference != actual:
        mismatches.append(f"{path}: {reference!r} != {actual!r}")


def run_verify(constants, stats: list, rust_source: str) -> int:
    """Compile the generated Rust and compare every constant with its Python object."""
    for group in constants.values():
        for const in group.values():
            for f in dataclasses.fields(type(const.obj)):
                check_value_fits(getattr(const.obj, f.name), f,
                                 f"{const.group}::{const.name}.{f.name}")

    manifest = {
        "counts": {group: len(consts) for group, consts in constants.items()},
        "names": {group: sorted(consts) for group, consts in constants.items()},
        "values": {
            f"{group}.{name}": canonical(const.obj)
            for group, consts in constants.items()
            for name, const in consts.items()
        },
    }
    for group, consts in constants.items():
        for name, const in consts.items():
            if const.alias_of:
                twin = constants["fm26"][const.alias_of.split("::")[-1]]
                assert canonical(const.obj) == canonical(twin.obj), name

    with tempfile.TemporaryDirectory(prefix="gen_layouts_verify_") as tmp:
        work = Path(tmp)
        layout_path = work / "layouts.rs"
        # Inner doc comments cannot come from a macro expansion; the throwaway copy turns
        # the file header's `//!` lines into plain comments, tokens unchanged otherwise.
        sanitized = "\n".join(
            "//" + line[3:] if line.startswith("//!") else line
            for line in rust_source.splitlines()
        ) + "\n"
        layout_path.write_text(sanitized)
        (work / "check.rs").write_text(verify_program(constants, layout_path))
        rustc = shutil.which("rustc") or "rustc"
        compiled = subprocess.run(
            [rustc, "--edition", "2024", str(work / "check.rs"), "-o", str(work / "check")],
            capture_output=True, text=True,
        )
        if compiled.returncode != 0:
            raise SystemExit(f"verify program failed to compile:\n{compiled.stderr}")
        result = subprocess.run([str(work / "check")], capture_output=True, text=True)
        if result.returncode != 0:
            raise SystemExit(f"verify program failed to run: {result.stderr.strip()}")
        actual = json.loads(result.stdout)

    mismatches = []
    diff(manifest, actual, "", mismatches)
    for group in ("fm26", "fm27"):
        per_type: dict[str, int] = {}
        for const in constants[group].values():
            per_type[const.cls] = per_type.get(const.cls, 0) + 1
        print(f"  {group}:")
        for cls_name in sorted(per_type):
            print(f"    {cls_name}: {per_type[cls_name]}")
    print(f"  compared {sum(len(c) for c in constants.values())} constants, "
          f"{sum(len(dataclasses.fields(type(c.obj))) for cs in constants.values() for c in cs.values())} fields")
    print("  registered entries per build:")
    for build, group, count in stats:
        measured = " (measured here)" if build in MEASURED_BUILDS else ""
        print(f"    {build}: {count}{measured}")
    if mismatches:
        print("VERIFY FAILED:")
        for message in mismatches[:20]:
            print(f"  {message}")
        return 1
    print("VERIFY OK: every Rust constant equals its Python object.")
    return 0


def format_rust(source: str) -> str:
    """Format the generated file the way `cargo fmt` does.

    The repository gates on `cargo fmt --check`, so the generated file must be formatted. Doing
    it here keeps `--check` and the format gate in agreement; without it, one of the two fails
    the moment either runs.
    """
    rustfmt = shutil.which("rustfmt")
    if not rustfmt:
        raise SystemExit("rustfmt is required to generate layouts.rs (rustup component add rustfmt)")
    result = subprocess.run(
        [rustfmt, "--edition", "2024", "--emit", "stdout"],
        input=source, capture_output=True, text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"rustfmt failed on the generated file:\n{result.stderr}")
    return result.stdout


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true",
                        help="exit 1 when layouts.rs is not up to date")
    parser.add_argument("--verify", action="store_true",
                        help="compile the generated Rust and compare it with fmsave")
    args = parser.parse_args()

    constants, stats, seen = build_model()
    rust_source = format_rust(generate_rust(constants, seen))
    print("constants per edition:")
    for group in ("fm26", "fm27"):
        aliases = sum(1 for c in constants[group].values() if c.alias_of)
        print(f"  {group}: {len(constants[group])} constants "
              f"({aliases} shared with the other edition)")

    on_disk = OUT.read_text() if OUT.exists() else None
    if on_disk != rust_source:
        if args.check:
            print(f"{OUT} is not up to date; run tools/gen/gen_layouts.py")
            return 1
        tmp = OUT.with_suffix(".rs.tmp")
        tmp.write_text(rust_source)
        os.replace(tmp, OUT)
        print(f"wrote {OUT.relative_to(ROOT)}")
    else:
        print(f"{OUT.relative_to(ROOT)} is up to date")

    if args.verify:
        return run_verify(constants, stats, rust_source)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
