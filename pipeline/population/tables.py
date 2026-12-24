"""The arithmetic behind the population package: rounding, fitting and choosing destinations.

Standard library only and free of file names, so it can be tested with made-up towns.
"""
import math


def fit(seed: list[list[float]], rows: list[float], columns: list[float] | None, cap: list[list[float]] | None = None, rounds: int = 200) -> list[list[float]]:
    """Iterative proportional fitting: scales `seed` until its rows and columns add up as given.
    With `cap`, no cell passes its limit. Rows win where both cannot be met."""
    table = [list(r) for r in seed]
    for _ in range(rounds):
        if columns:
            sums = [sum(c) for c in zip(*table)]
            table = [[v * columns[j] / sums[j] if sums[j] else 0.0 for j, v in enumerate(r)] for r in table]
        for i, r in enumerate(table):
            total = sum(r)
            table[i] = [v * rows[i] / total for v in r] if total else r
            if cap:
                table[i] = under(table[i], cap[i])
    return table


def under(row: list[float], cap: list[float]) -> list[float]:
    """The same sum with no cell over its cap, as long as the caps leave room."""
    row = list(row)
    for _ in range(len(row)):
        spill = sum(max(0.0, v - c) for v, c in zip(row, cap))
        if spill < 1e-6:
            break
        row = [min(v, c) for v, c in zip(row, cap)]
        room = [c - v if v > 0 else 0.0 for v, c in zip(row, cap)]
        if sum(room) <= 0:
            break
        part = min(1.0, spill / sum(room))
        row = [v + part * r for v, r in zip(row, room)]
    return row


def gravity(rows: list[float], columns: list[float], km: list[list[float]], decay: float) -> list[list[float]]:
    """Trips from each row to each column: more to where there is more to do, fewer to far places."""
    seed = [[c * math.exp(-decay * d) for c, d in zip(columns, line)] for line in km]
    scale = sum(rows) / sum(columns)
    return fit(seed, rows, [c * scale for c in columns])


def shares(table: list[list[float]], county: list[int], columns: list[int] | None = None) -> list[tuple[float, float, float]]:
    """Per row: the part staying in its own district, elsewhere in its county, and leaving it."""
    columns = columns or county
    out = []
    for i, r in enumerate(table):
        total = sum(r) or 1.0
        near = sum(v for j, v in enumerate(r) if columns[j] == county[i] and j != i)
        out.append((r[i] / total, near / total, 1 - (r[i] + near) / total))
    return out


def search(f, low: float, high: float, steps: int = 30) -> float:
    """Where the falling function f crosses zero."""
    for _ in range(steps):
        middle = (low + high) / 2
        low, high = (middle, high) if f(middle) > 0 else (low, middle)
    return (low + high) / 2


def match_shares(table: list[list[float]], county: list[int], columns_county: list[int], wanted: list[tuple[float, float, float]],
                 columns: list[float], rounds: int = 300) -> list[list[float]]:
    """Fits the three shares of every row and the column sums at the same time. Shares win."""
    table = [list(r) for r in table]
    rows = [sum(r) for r in table]
    for _ in range(rounds):
        sums = [sum(c) for c in zip(*table)]
        table = [[v * columns[j] / sums[j] if sums[j] else 0.0 for j, v in enumerate(r)] for r in table]
        for i, r in enumerate(table):
            kind = [0 if j == i else 1 if columns_county[j] == county[i] else 2 for j in range(len(r))]
            have = [sum(v for v, k in zip(r, kind) if k == n) for n in range(3)]
            table[i] = [v * wanted[i][k] * rows[i] / have[k] if have[k] else 0.0 for v, k in zip(r, kind)]
    return table


def stay_shares(table: list[list[float]], staying: list[float], columns: list[float], rounds: int = 60) -> list[list[float]]:
    """Fits only the part of each row that stays in its own district, and the column sums."""
    table = [list(r) for r in table]
    rows = [sum(r) for r in table]
    for _ in range(rounds):
        sums = [sum(c) for c in zip(*table)]
        table = [[v * columns[j] / sums[j] if sums[j] else 0.0 for j, v in enumerate(r)] for r in table]
        for i, r in enumerate(table):
            rest = sum(r) - r[i]
            table[i] = [staying[i] * rows[i] if i == j else v * (1 - staying[i]) * rows[i] / rest if rest else 0.0 for j, v in enumerate(r)]
    return table


def whole(values: list[float]) -> list[int]:
    """Rounded so that the sum is the rounded sum: the largest remainders go up."""
    out = [math.floor(v) for v in values]
    order = sorted(range(len(values)), key=lambda i: (out[i] - values[i], i))
    for i in order[:round(sum(values)) - sum(out)]:
        out[i] += 1
    return out


def inside(x: float, y: float, rings: list[list[tuple[float, float]]]) -> bool:
    """Even-odd rule over all rings, so holes and islands work."""
    odd = False
    for ring in rings:
        x1, y1 = ring[-1]
        for x2, y2 in ring:
            if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
                odd = not odd
            x1, y1 = x2, y2
    return odd
