"""Read layouts for the 27.2.0+2531741 save, compared with 27.2.1.

The counted club table closes all 22,362 numbered rows with the same five
additional full-finance bytes as 27.1.1 and 27.2.1. The stadium table walks
28,207 rows including ordinal zero (180 inline names), with the same stride
and offsets as 27.2.1. The 27.2.0 nation-only career does not prove a squad
planner layout, and this read registration does not grant Rust edit support.
"""

from dataclasses import replace

from layouts.fm27_27_2_1 import LAYOUTS as LAYOUTS_27_2_1
from layouts.fm27_27_2_1 import CLUB_TABLE_27_1_1, SPONSOR_CHAINS_27_2, STADIUM_TABLE_27_2, TRAINING_27_2

BUILD = "27.2.0+2531741"
KNOWN_BUILDS = (BUILD,)
LAYOUTS = tuple(
    replace(entry, build=BUILD)
    for entry in LAYOUTS_27_2_1
    if type(entry.layout).__name__ != "SquadPlannerLayout"
)
