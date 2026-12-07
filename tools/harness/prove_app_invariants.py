# /// script
# requires-python = ">=3.10"
# dependencies = ["z3-solver==5.5.0.0"]
# ///
"""Check models of app invariants with uv run tools/harness/prove_app_invariants.py."""

from z3 import (
    And, BitVec, BitVecVal, Concat, Function, If, Implies, Int,
    IntSort, Not, Or, Solver, ULT, sat, unsat,
)


def prove(name, claim, *assumptions):
    solver = Solver()
    solver.set(timeout=5_000)
    solver.add(*assumptions, Not(claim))
    result = solver.check()
    if result != unsat:
        detail = solver.model() if result == sat else solver.reason_unknown()
        raise AssertionError(f"{name}: {detail}")
    print(f"Proved {name}")


def prove_picker_step():
    current, blocked, count, delta = (Int(name) for name in ("current", "blocked", "count", "delta"))
    largest_index = (1 << 64) - 1
    total = current + delta
    next_index = total % count
    prove(
        "picker addition fits i128 and the remainder is a valid index",
        And(-(1 << 127) <= total, total < (1 << 127), 0 <= next_index, next_index < count),
        0 <= current, current <= largest_index, 3 <= count, count <= largest_index,
        -(1 << 31) <= delta, delta < (1 << 31),
    )

    # Deterministic advance. If both probes reach the blocked index, it is a fixed point.
    # The predicate is true for the first probe and closed under each later step.
    advance = Function("advance", IntSort(), IntSort())
    index = Int("index")
    first = advance(current)
    second = advance(first)
    prove(
        "picker can terminate after two blocked probes",
        And(first == blocked, Implies(index == blocked, advance(index) == blocked)),
        first == blocked,
        second == blocked,
    )


def prove_sort_prefix():
    left_len, right_len = Int("left_len"), Int("right_len")
    left = [BitVec(f"left_{i}", 8) for i in range(8)]
    right = [BitVec(f"right_{i}", 8) for i in range(8)]

    def pack(bytes_, length):
        return Concat(*(If(i < length, byte, BitVecVal(0, 8)) for i, byte in enumerate(bytes_)))

    def precedes_at(i):
        earlier_bytes_equal = [And(j < left_len, j < right_len, left[j] == right[j]) for j in range(i)]
        return And(
            *earlier_bytes_equal,
            i < right_len,
            Or(i == left_len, And(i < left_len, ULT(left[i], right[i]))),
        )

    # Lengths are truncated to eight. A decision within that prefix survives any appended tail.
    prove(
        "a smaller packed sort prefix implies lexical order",
        Implies(ULT(pack(left, left_len), pack(right, right_len)), Or(*(precedes_at(i) for i in range(8)))),
        0 <= left_len, left_len <= 8, 0 <= right_len, right_len <= 8,
    )


def prove_counting_sort_rank():
    start, size, before, after = (Int(name) for name in ("start", "size", "before", "after"))
    next_start, next_before = Int("next_start"), Int("next_before")
    prove(
        "counting sort ranks preserve tie order and keep buckets disjoint",
        And(start + before < start + after, start + after < next_start + next_before),
        0 <= before, before < after, after < size, start + size <= next_start, 0 <= next_before,
    )


if __name__ == "__main__":
    prove_picker_step()
    prove_sort_prefix()
    prove_counting_sort_rank()
