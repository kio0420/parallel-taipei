// A made-up line of three stations; no real data.
import assert from "node:assert/strict";
import { test } from "node:test";
import { linesAt, open, trainAt, trainsAt, whereabouts, type DayFile } from "../src/day.ts";
import { aboutTarget, clock, tally, tell } from "../src/words.ts";

const day = open({
  format: 1,
  first_minute: 360,
  lines: [{ id: "A", name: "甲線" }],
  stations: [["一", 121.5, 25], ["二", 121.51, 25], ["三", 121.52, 25]],
  routes: [{ line: 0, capacity: 10, stops: [0, 1, 2], arrive: [0, 60, 200], dwell: [0, 20, 0] }],
  trains: [[0, 21600, [4, 8]], [0, 21700, [1, 2]]],
  waiting_steps: [[3, 2, -5], [0, 1, 0], [0, 0, 0]],
  inside: [3, 9, 0],
  aboard: [0, 4, 0],
  passengers: [{ from: 0, to: 2, steps: [[21500, "enter", 0], [21560, "wait", 0], [21600, "full", 0], [21700, "board", 1], [21900, "alight", 2], [21900, "change", 2], [21900, "wait", 2], [21960, "exit", 2]] }],
  report: {} as DayFile["report"],
});

test("a train moves between stops and stands at them", () => {
  assert.equal(trainAt(day, 0, 21599), null);
  assert.deepEqual([trainAt(day, 0, 21630)!.leg, trainAt(day, 0, 21630)!.part], [0, 0.5]);
  const standing = trainAt(day, 0, 21670)!;
  assert.deepEqual([standing.leg, standing.part, standing.riders], [1, 0, 8]);
  assert.equal(trainAt(day, 0, 21740)!.part, 0.5);
  assert.equal(trainAt(day, 0, 21800), null);
});

test("lines add up their trains", () => {
  assert.deepEqual(linesAt(day, trainsAt(day, 21750)), [{ trains: 2, riders: 9, fullest: 0.8 }]);
});

test("waiting people are rebuilt from the steps", () => {
  assert.deepEqual(day.waiting[0], [3, 5, 0]);
});

test("a followed passenger is in one place at a time", () => {
  const at = (t: number) => whereabouts(day.passengers[0], t);
  assert.deepEqual([at(21499), at(21650), at(21800), at(21930), at(21960)], [null, { station: 0 }, { train: 1 }, { station: 2 }, null]);
});

test("the story is told once per event, with clock times past midnight", () => {
  const told = tell(day, day.passengers[0]).map((s) => s.text);
  assert.deepEqual(told, ["從一進站", "在一月台候車", "甲線往三滿載，等下一班", "搭上甲線往三", "在三下車", "在三月台候車", "從三出站"]);
  assert.equal(clock(24 * 3600 + 5 * 60), "00:05");
});

test("missed aims are counted and told in words", () => {
  const target = (label: string, result: string) => ({ metric: "甲", aim: "誤差 5% 以下", what: "乙", result, label, why: "丙。" });
  const all = [target("未達標", "9%"), target("未驗證", "沒有資料"), target("未驗證", "1%"), target("已檢驗", "4%")];
  assert.equal(tally(all), "哪些目標沒有達到？（1 項未達標，2 項無法驗證）");
  assert.deepEqual(aboutTarget(all[0]), ["未達標：甲", "乙。結果 9%，目標是誤差 5% 以下。丙。"]);
  assert.equal(aboutTarget(all[1])[1], "乙。結果沒有資料，目標是誤差 5% 以下。丙。");
});
