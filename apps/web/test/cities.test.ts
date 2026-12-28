import assert from "node:assert/strict";
import { test } from "node:test";
import { about, facts, headline, more, recovered, spread, step, underWay, type Answer, type City, type Dot, type Row } from "../src/cities.ts";

const row = (change: number, sure = true): Row => ({ name: "甲區", journeys: 1, before: 20, after: 20 + change, change, given_up: 0, seeds: [change, change], sure });
const city = (off = 0): City => ({
  trips: 100, mean: 20, median: 15, slowest_tenth: 60, on_time_percent: 90, wait: 4, changes: 0.5, unfinished: 0, no_way: 0, called_off: off,
  by_kind: { walk: 25_000, bike: 1, transit: 2, car: 3, motorcycle: 4 }, metro: { riders: 9, left_behind: 1_200 },
});
const answer = (difference: number, sure = true): Answer => ({
  before: city(), after: city(), difference, seeds: [difference - 0.2, difference + 0.2], sure, finer: null, longer_by_5_percent: 1, shorter_by_5_percent: 1, longer_by_60: 0,
  recovery_min: 35, zones: [], worst: [], best: [], ages: [], kinds: [],
});

test("people move between their start and end, and only then", () => {
  // From 07:00 for 10 minutes; in the changed city for 20.
  const late: Dot = [0, 5000, 10000, 5100, 10200, [2520, 60, 3], [2520, 120, 3]];
  assert.deepEqual(underWay([late], 0, 7 * 3600 - 10), []);
  assert.deepEqual(underWay([late], 0, 7 * 3600 + 300), [{ lon: 121.505, lat: 25.01, mood: 0 }]);
  assert.deepEqual(underWay([late], 0, 7 * 3600 + 600), []);
  assert.deepEqual(underWay([late], 1, 7 * 3600 + 600), [{ lon: 121.505, lat: 25.01, mood: 1 }]);
  const early: Dot = [0, 5000, 10000, 5100, 10200, [2520, 120, 3], [2520, 60, 3]];
  assert.equal(underWay([early], 1, 7 * 3600)[0].mood, -1);
  const same: Dot = [0, 5000, 10000, 5100, 10200, [2520, 60, 3]];
  assert.equal(underWay([same], 1, 7 * 3600)[0].mood, 0);
  const home: Dot = [0, 5000, 10000, 5100, 10200, [2520, 60, 3], null];
  assert.equal(underWay([home], 0, 7 * 3600).length, 1);
  assert.equal(underWay([home], 1, 7 * 3600).length, 0, "stays at home in the changed city");
});

test("a district is coloured only when every run agrees, on one scale", () => {
  assert.deepEqual([0.05, 0.2, 0.5, 2, 5, 99].map((c) => step(row(c))), [0, 1, 2, 3, 4, 4]);
  assert.equal(step(row(-2.5)), -3);
  assert.equal(step(row(9, false)), 0);
  assert.equal(about(row(9, false)), "看不出確定的差別");
});

test("words", () => {
  assert.equal(more(1.24), "+1.2 分");
  assert.equal(more(-1.26), "−1.3 分");
  assert.equal(more(-0.04), "0.0 分");
  assert.equal(headline(answer(1.2)), "平均每趟多花 1.2 分鐘");
  assert.equal(headline(answer(-1.2)), "平均每趟少花 1.2 分鐘");
  assert.equal(headline(answer(1.2, false)), "整個城市的平均看不出差別");
  assert.equal(spread(answer(1)), "5 個種子的範圍：+0.8 分至 +1.2 分");
  assert.equal(spread({ ...answer(1), finer: 1.1 }), "5 個種子的範圍：+0.8 分至 +1.2 分；換成 10% 抽樣是 +1.1 分");
  assert.match(recovered(answer(1), "first_day"), /35 分鐘/);
  assert.equal(recovered(answer(1), "adapted"), "");
  assert.deepEqual(facts(answer(1)).find((f) => f[0] === "走路"), ["走路", "2.5 萬趟", "2.5 萬趟"]);
  assert.deepEqual(facts(answer(1)).find((f) => f[0] === "沒走完的行程"), ["沒走完的行程", "0 趟", "0 趟"]);
  assert.equal(facts({ ...answer(1), after: city(5) }).length, facts(answer(1)).length + 1);
});
