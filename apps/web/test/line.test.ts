import assert from "node:assert/strict";
import { test } from "node:test";
import { add, between, facts, headline, MOST_STOPS, move, origins, read, remove, rough, scenario, spread, toDegrees, toMetres, warnings, type Metres, type Stops, type Told } from "../src/line.ts";

const legs = Array.from({ length: 5 }, () => [90, 120]);
const told = (riders?: number, fullest = [1, 2, 3, 4, 5]): Told => ({
  metres: [4_200, 4_400], minutes: [[9, 10], [12, 13], [9, 10], [14, 15], [8, 9]], seconds: [legs, legs], buses: 4, covered_percent: 30, routes: [[0, 30]],
  road: [[[0, 0], [4_000, 0]], [[4_000, 0], [0, 0]]],
  ...(riders === undefined ? {} : { riders, by_period: [0, 1, 2, 3, 4], instead: [riders / 10, riders / 5, riders * 0.7] as [number, number, number], boarding: [1, 2, 3], fullest }),
});
const three: Stops = [[0, 0], [1_000, 0], [2_000, 0]];

test("stops can be put, moved and taken away without touching the old list", () => {
  assert.deepEqual(add(three, [3_000, 0]).length, 4);
  assert.deepEqual(move(three, 1, [900, 50])[1], [900, 50]);
  assert.deepEqual(remove(three, 0), [[1_000, 0], [2_000, 0]]);
  assert.deepEqual(three, [[0, 0], [1_000, 0], [2_000, 0]]);
  const full = Array.from({ length: MOST_STOPS }, (_, i): Metres => [i, 0]);
  assert.equal(add(full, [9, 9]), full);
  assert.equal(between(full, [9, 9]), full);
});

test("a click on the line puts the stop in its place", () => {
  assert.deepEqual(between(three, [1_400, 30])[2], [1_400, 30]);
  assert.deepEqual(between(three, [300, -20])[1], [300, -20]);
});

test("places survive the way to degrees and back", () => {
  for (const at of [[0, 0], [12_345, -6_789], [-20_001, 7]] as Metres[]) {
    const back = toMetres(toDegrees(at));
    assert.ok(Math.abs(back[0] - at[0]) <= 1 && Math.abs(back[1] - at[1]) <= 1);
  }
});

test("a guess is told with two digits and a range", () => {
  assert.deepEqual([4, 14, 144, 1_449, 12_345].map(rough), ["不到 10", "10", "140", "1,400", "12,000"]);
  assert.equal(headline(told()), "計算乘客中…");
  assert.equal(headline(told(3)), "幾乎沒有人搭");
  assert.equal(headline(told(3_456)), "一天約 3,500 人次");
  assert.equal(spread(told(1_000), { low: 0.7, high: 1.5, lines: 8 }), "可能是 700 到 1,500 人次。");
  assert.equal(spread(told(3), { low: 0.7, high: 1.5, lines: 8 }), "");
  assert.deepEqual(facts(told())[0], ["早上尖峰，去程／回程", "12／13 分"]);
  assert.deepEqual(origins(told(1_000)).map((o) => o[1]), ["10%", "20%", "70%"]);
  assert.deepEqual(origins(told(2)), []);
});

test("full buses and long ways round are pointed out", () => {
  assert.deepEqual(warnings(told(100)), []);
  assert.match(warnings(told(100, [0, 61, 0, 80, 0]))[0], /^早上尖峰、傍晚尖峰/);
  assert.match(warnings({ ...told(100), metres: [12_000, 12_000] })[0], /繞/);
});

test("the file for the full model can be opened again", () => {
  const text = JSON.stringify(scenario("測試", three, 12, told(100)));
  const again = read(text);
  assert.deepEqual([again.headway, again.name, again.stops.length], [12, "測試", 3]);
  again.stops.forEach((s, i) => assert.ok(Math.hypot(s[0] - three[i][0], s[1] - three[i][1]) < 2));
  const event = JSON.parse(text).event;
  assert.deepEqual([event.out.length, event.out[0].length], [5, 2]);
  for (const bad of ["{", "{}", "null", '{"event":{"type":"rain"}}', JSON.stringify({ event: { ...event, headway_min: 7 } }), JSON.stringify({ event: { ...event, stops: [[0, 0], [1, 1]] } }), JSON.stringify({ event: { ...event, stops: [event.stops[0]] } })])
    assert.throws(() => read(bad), Error, bad);
});
