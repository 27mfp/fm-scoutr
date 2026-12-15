"""Read layouts measured on a 27.2.1+2536568 save (game_db 4000, training_man 32).

The 27.1.1 club walk reaches all 32,628 numbered footers; its extra five bytes also
shift the balance and everything after it in the sponsor prefix. 29,252 grounds,
including 158 inline names, reach the closing marker with a 184-byte stride. Four
training calendars reach the mentoring counts with the new weekly framing.
These are read measurements, not certification of arbitrary future builds or edits.
"""

from dataclasses import replace

from fmsave._layouts import LayoutEntry, fm27_27_0_0 as base
from layouts.fm27_27_1_1 import CLUB_TABLE as CLUB_TABLE_27_1_1

BUILD = "27.2.1+2536568"
# The differential harness needs this build's own layout for every read. Rust
# separately gates writes on its full-build registry, not these read registrations.
KNOWN_BUILDS = (BUILD,)

STADIUM_TABLE_27_2 = replace(
    base.STADIUM_TABLE,
    row_bytes=184,
    pitch_min_length_offset=70,
    pitch_min_width_offset=72,
    pitch_max_length_offset=74,
    pitch_max_width_offset=76,
    flags_offset=159,
    name_length_offset=161,
    name_offset=165,
)
TRAINING_27_2 = replace(
    base.TRAINING,
    week_lead_byte=0x0C,
    week_record_fixed_bytes=81,
    block_tail_bytes=33,
)
SPONSOR_CHAINS_27_2 = replace(
    base.SPONSOR_CHAINS,
    prefix_suffix_bytes=73,
    prefix_suffix_fixed=((11, b"\0"), (15, b"\0"), (20, b"\xff\0"), (48, bytes(4))),
    prefix_suffix_date_offsets=(35, 39, 43),
    balance_offset=27,
)
_READS = {
    id(base.CLUB_TABLE): CLUB_TABLE_27_1_1,
    id(base.STADIUM_TABLE): STADIUM_TABLE_27_2,
    id(base.TRAINING): TRAINING_27_2,
    id(base.SPONSOR_CHAINS): SPONSOR_CHAINS_27_2,
}
LAYOUTS = tuple(
    LayoutEntry(entry.region, 27 if entry.region == "tactics_man" else entry.schema,
                BUILD, _READS.get(id(entry.layout), entry.layout))
    for entry in base.LAYOUTS
)
