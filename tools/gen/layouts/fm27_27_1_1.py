"""Layouts measured on FM27 build 27.1.1+2511875.

`fmsave` 0.11.0 registers one FM27 build, 27.0.0+2486695. This module registers the build the
game updated to, from measurements taken on the career that build wrote; `gen_layouts.py` loads
it beside the reference's own modules, so `layouts.rs` carries the same numbers.

One framing changed between the two builds. The opaque finance block that closes a club row is
five bytes longer: a full-finance row walked with 27.0.0's 67 bytes there lands five bytes short
of its own footer, and with 72 it lands on every one of the displayed table's 21,496 rows. Every
other registration is inherited unchanged, and fmsave's 32 readers pass their structural checks
on that career with those numbers.

These registrations establish structural compatibility, not in-game verification.
Unregistered layouts must not fall back to another game edition.
"""

from __future__ import annotations

from dataclasses import replace

from fmsave._layouts import LayoutEntry
from fmsave._layouts import fm27_27_0_0 as _fitted

BUILD = "27.1.1+2511875"
KNOWN_BUILDS: tuple[str, ...] = (BUILD,)

# A full-finance row's closing block, measured on the 27.1.1 career: the rows are five bytes
# longer than 27.0.0's numbers allow, and the five sit inside the last fixed step of the
# finance walk. Nothing else in the row moved - the names, the two count-led steps and the
# team-count block all land where 27.0.0 puts them.
CLUB_TABLE = replace(
    _fitted.CLUB_TABLE,
    full_finance=(
        *_fitted.CLUB_TABLE.full_finance[:-1],
        replace(_fitted.CLUB_TABLE.full_finance[-1], lead_bytes=72),
    ),
)

LAYOUTS = tuple(
    LayoutEntry(entry.region, entry.schema, BUILD, CLUB_TABLE)
    if entry.layout is _fitted.CLUB_TABLE
    else LayoutEntry(entry.region, entry.schema, BUILD, entry.layout)
    for entry in _fitted.LAYOUTS
)
