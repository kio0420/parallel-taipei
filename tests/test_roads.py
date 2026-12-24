import struct
import sys
import unittest
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "roads"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline" / "transit"))
import check_package
import road_network as rn


def way(line, highway="secondary", **tags):
    """A made-up way; points are given in steps of about 100 m."""
    return {t: None for t in rn.TAGS} | {"highway": highway, "line": [(121.5 + x / 1000, 25 + y / 1000) for x, y in line]} | tags


def modes(**tags):
    return rn.modes(way([(0, 0), (1, 0)], **tags), Counter())


def square(**tags):
    return way([(0, 0), (1, 0), (1, 1), (0, 1), (0, 0)], name="環", **tags)


class Tags(unittest.TestCase):
    def test_who_may_drive(self):
        both, car, rider = rn.CAR | rn.MOTORCYCLE, rn.CAR, rn.MOTORCYCLE
        self.assertEqual(modes(), both)
        self.assertEqual(modes(highway="footway"), 0)
        self.assertEqual(modes(motorcycle="no"), car)
        self.assertEqual(modes(motorcycle=">250 cc"), car)
        self.assertEqual(modes(access="private"), 0)
        self.assertEqual(modes(access="no", motor_vehicle="yes"), both)
        self.assertEqual(modes(highway="service", motorcycle="designated"), rider)
        self.assertEqual(modes(highway="service", service="parking_aisle"), 0)
        self.assertEqual(modes(highway="cycleway"), 0)

    def test_motorcycles_on_fast_roads_need_a_tag(self):
        notes = Counter()
        self.assertEqual(rn.modes(way([(0, 0), (1, 0)], highway="trunk"), notes), rn.CAR)
        self.assertEqual(notes["motorcycles_unknown_taken_as_banned"], 1)
        self.assertEqual(modes(highway="trunk", motorcycle="yes"), rn.CAR | rn.MOTORCYCLE)

    def test_directions(self):
        d = lambda **tags: rn.directions(way([(0, 0), (1, 0)], **tags), Counter())
        self.assertEqual([d(), d(oneway="yes"), d(oneway="-1"), d(highway="motorway"), d(highway="motorway", oneway="no")],
                         [(True, True), (True, False), (False, True), (True, False), (True, True)])

    def test_numbers(self):
        self.assertEqual([rn.number(t) for t in ("50", "50kmh", "50|40", "30 mph", "0", "q", None)], [50, 50, None, None, None, None, None])

    def test_lines(self):
        wkb = struct.pack("<BII4d", 1, 2, 2, 121.5, 25.0, 121.6, 25.1)
        self.assertEqual(rn.linestring(wkb), [(121.5, 25.0), (121.6, 25.1)])
        self.assertEqual(rn.linestring(struct.pack("<BI2d", 1, 1, 121.5, 25.0)), [])


class Build(unittest.TestCase):
    def roads(self, *ways, signals=()):
        net, report = rn.build(list(ways), {(121.5 + x / 1000, 25 + y / 1000) for x, y in signals})
        self.assertEqual(check_package.road_problems(net), [])
        name = lambda r: net["names"][r[4]] if r[4] >= 0 else None
        return [(name(r), r) for r in net["roads"]], net, report

    def test_roads_meet_only_where_they_share_a_point(self):
        street = way([(0, 0), (1, 0), (2, 0)], name="街")
        crossing = way([(1, -1), (1, 0), (1, 1)], name="巷")
        bridge = way([(0.5, -1), (0.5, 1)], name="橋", bridge="yes")
        links = way([(0, 0), (0.5, 1)]), way([(1, -1), (0.5, -1)])
        found, net, _ = self.roads(street, crossing, bridge, *links)
        self.assertEqual(Counter(n for n, _ in found), {"街": 2, "巷": 2, "橋": 1, None: 1 + 1})
        self.assertEqual([r[5] for n, r in found if n == "橋"], [1])

    def test_a_road_cut_into_equal_ways_becomes_one_again(self):
        line = [(0, 0), (1, 0), (2, 0), (3, 0)]
        parts = [way([a, b], name="路") for a, b in zip(line, line[1:])]
        parts[1]["line"].reverse()
        found, *_ = self.roads(*parts)
        self.assertEqual(len(found), 1)
        self.assertAlmostEqual(found[0][1][2] / 10, 303, delta=1)
        found, *_ = self.roads(*parts, signals=[(2, 0)])
        self.assertEqual(len(found), 2)

    def test_a_one_way_road_keeps_its_direction_when_part_of_it_is_drawn_backwards(self):
        there = way([(0, 0), (3, 0)], name="去", oneway="yes"), way([(5, 0), (3, 0)], name="去", oneway="-1")
        found, net, _ = self.roads(*there, way([(5, 0), (3, 3), (0, 0)], name="回", oneway="yes"))
        rows = [r for n, r in found if n == "去"]
        self.assertEqual(len(rows), 1)
        a, b, along, against = rows[0][0], rows[0][1], rows[0][6], rows[0][7]
        start, end = (a, b) if along else (b, a)
        self.assertNotEqual(bool(along), bool(against))
        self.assertEqual([net["points"][p][0] for p in (start, end)], [121.5, 121.505])

    def test_different_lanes_or_opposite_one_ways_stay_apart(self):
        found, *_ = self.roads(way([(0, 0), (1, 0)], lanes="4", oneway="no"), way([(1, 0), (2, 0)], lanes="2"))
        self.assertEqual(sorted(r[6][0] for _, r in found), [1, 2])
        loop = square(oneway="yes")
        found, *_ = self.roads(loop, way([(0, 0), (5, 0)], name="外"))
        ring = [r for n, r in found if n == "環"]
        self.assertTrue(all((r[6] == 0) != (r[7] == 0) for r in ring))

    def test_one_way_dead_ends_and_islands_are_left_out(self):
        trap = way([(1, 0), (5, 0)], name="單行死路", oneway="yes")
        island = way([(20, 20), (21, 20)], name="孤島")
        found, _, report = self.roads(square(), way([(0, 0), (1, 1)], name="環"), trap, island)
        self.assertEqual({n for n, _ in found}, {"環"})
        self.assertEqual(set(report["main_roads_dropped_m"]), {"單行死路 (secondary)", "孤島 (secondary)"})

    def test_a_road_only_motorcycles_can_leave_is_closed_to_cars(self):
        out = way([(5, 0), (6, 3), (1, 1)], name="機車道", highway="service", motorcycle="designated", oneway="yes")
        found, *_ = self.roads(square(), way([(1, 0), (5, 0)], name="引道", oneway="yes"), out)
        self.assertEqual({r[6][2] for n, r in found if n in ("引道", "機車道")}, {rn.MOTORCYCLE})

    def test_ramps_between_ordinary_roads_are_open_to_motorcycles(self):
        fast = way([(5, 5), (0, 1)], name="快", highway="trunk")
        ramp = way([(1, 1), (3, 3)], name="匝道", highway="trunk_link")
        onto = way([(3, 3), (5, 5)], name="上快速道路", highway="trunk_link")
        lane = way([(3, 3), (3, 0), (1, 0)], name="機車道", highway="unclassified", motorcycle="designated")
        found, _, report = self.roads(square(), fast, ramp, onto, lane)
        self.assertEqual({n: r[6][2] for n, r in found if n != "環"}, {"快": 1, "匝道": 3, "上快速道路": 1, "機車道": 2})
        self.assertEqual(set(report["ramps_opened_to_motorcycles_m"]), {"匝道"})

    def test_unnamed_dead_alleys_go_but_named_ones_stay(self):
        alley = [way([(0, 0), (-1, 0)], highway="service"), way([(-1, 0), (-2, 0)], highway="service")]
        village = way([(1, 1), (3, 3)], highway="service", name="村")
        found, *_ = self.roads(square(), *alley, village)
        self.assertEqual({n for n, _ in found}, {"環", "村"})

    def test_missing_values_take_the_median_of_their_class(self):
        known = [way([(i, 5), (i + 1, 5)], maxspeed=str(v), lanes=str(n)) for i, (v, n) in enumerate([(40, 2), (60, 6), (70, 6)])]
        found, _, report = self.roads(*known, way([(3, 5), (4, 5)], name="缺"), way([(4, 5), (5, 5)], name="單", highway="tertiary"))
        self.assertEqual([r[6][:2] for n, r in found if n == "缺"], [[3, 60]])
        self.assertEqual([r[6][:2] for n, r in found if n == "單"], [[1, 30]])
        self.assertEqual(report["km"]["secondary"]["speed_guessed"], 0.25)

    def test_shapes_keep_their_bends(self):
        line = [(0, 0), (0.5, 0.001), (1, 0), (1, 1)]
        self.assertEqual(rn.simple([(121.5 + x / 1000, 25 + y / 1000) for x, y in line]), [(121.5, 25), (121.501, 25), (121.501, 25.001)])


class Package(unittest.TestCase):
    def test_problems_are_found(self):
        good = {"classes": [["a", 600]], "names": [], "points": [[121.5, 25, 0], [121.6, 25, 0], [121.7, 25, 0]],
                "roads": [[0, 1, 9, 0, -1, 0, [1, 50, 3], [1, 50, 3], []], [1, 2, 9, 0, -1, 0, [1, 50, 3], [1, 50, 1], []]]}
        # Motorcycles can go to the last point but not come back.
        self.assertEqual(check_package.road_problems(good), ["motorcycles cannot get everywhere: 1 of 3 points are cut off"])
        good["roads"][1][6] = [0, 50, 1]
        self.assertIn("road 1: bad lanes, speed or mode", check_package.road_problems(good))


if __name__ == "__main__":
    unittest.main()
