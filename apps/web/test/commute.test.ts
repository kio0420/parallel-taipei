import assert from "node:assert/strict";
import { test } from "node:test";
import { districts, reply, span, type Commutes } from "../src/commute.ts";

const c: Commutes = {
  about: { slots: [6.5 * 3600, 7 * 3600], seeds: 5, closed: { line: "板南線", from: "07:30", to: "09:30" } },
  pairs: { 新北市甲區: { 臺北市乙區: [[90, 0, 20, 15, 20, 25, 0], [80, 62, 20, 35, 50, 70, 12]], 臺北市丙區: [null, [80, 100, 20, 35, 35, 35, 0]] } },
};

test("the answer says what is usual, who meets the closure and who gives up", () => {
  const r = reply(c, "新北市甲區", "臺北市乙區", 1);
  assert.equal(r.headline, "35 到 70 分鐘");
  assert.match(r.rest.join(), /平常約 20 分鐘/);
  assert.match(r.rest.join(), /有 62 個會碰上停駛/);
  assert.match(r.rest.join(), /有 12 個等太久/);
  assert.match(reply(c, "新北市甲區", "臺北市丙區", 1).rest.join(), /全都會碰上.*都到得了/);
});

test("an untouched way is not blamed on the closure", () => {
  const r = reply(c, "新北市甲區", "臺北市乙區", 0);
  assert.equal(r.headline, "15 到 25 分鐘");
  assert.match(r.rest[0], /幾乎不受影響/);
});

test("when most give up, that comes first, not the time of the few who arrive", () => {
  const slots = c.pairs["新北市甲區"]["臺北市丁區"] = [[90, 100, 30, 55, 99, 132, 75], [90, 100, 30, null, null, null, 97]];
  assert.equal(slots.length, 2);
  const [some, none] = [0, 1].map((i) => reply(c, "新北市甲區", "臺北市丁區", i));
  assert.equal(some.headline, "多半到不了");
  assert.match(some.rest.join(), /有 75 個等太久而放棄.*55 到 132 分鐘/);
  assert.equal(none.headline, "多半到不了");
  assert.doesNotMatch(none.rest.join(), /null/);
  delete c.pairs["新北市甲區"]["臺北市丁區"];
});

test("crowds elsewhere slow those who never meet the closure", () => {
  c.pairs["新北市甲區"]["臺北市丁區"] = [[61, 0, 67, 60, 94, 106, 0], null];
  assert.match(reply(c, "新北市甲區", "臺北市丁區", 0).rest[0], /變擠/);
  delete c.pairs["新北市甲區"]["臺北市丁區"];
});

test("too few riders: no number at all", () => {
  for (const r of [reply(c, "新北市甲區", "臺北市丙區", 0), reply(c, "臺北市乙區", "新北市甲區", 1)]) assert.doesNotMatch(r.headline + r.rest.join(), /\d/);
});

test("every district once, Taipei first", () => {
  assert.deepEqual(new Set(districts(c)), new Set(["新北市甲區", "臺北市乙區", "臺北市丙區"]));
  assert.ok(districts(c)[0].startsWith("臺北市"));
  assert.equal(span(7.5 * 3600), "07:30–08:00");
});
