// Run after `npm run data`: the page's own arithmetic has to agree with the simulator's counts.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { open, trainsAt } from "../src/day.ts";

const day = open(JSON.parse(readFileSync(new URL("../public/data/day.json", import.meta.url), "utf8")));
let compared = 0;
for (let i = 0; i < day.inside.length; i++) {
  const t = day.first + i * 60;
  // While a train stands, only those staying on are aboard: between nobody and the smaller neighbour.
  let least = 0;
  let most = 0;
  for (const train of trainsAt(day, t)) {
    const riders = day.trains[train.id][2];
    const standing = train.part === 0 && t < day.trains[train.id][1] + train.route.arrive[train.leg] + train.route.dwell[train.leg];
    if (!standing) least += train.riders;
    most += standing ? Math.min(riders[train.leg - 1] ?? 0, riders[train.leg]) : train.riders;
  }
  assert.ok(least <= day.aboard[i] && day.aboard[i] <= most, `minute ${i}: ${least} <= ${day.aboard[i]} <= ${most}`);
  const waiting = day.waiting.reduce((sum, w) => sum + w[i], 0);
  assert.ok(day.waiting.every((w) => w[i] >= 0) && waiting + day.aboard[i] <= day.inside[i], `minute ${i}: more people than are inside`);
  compared++;
}
for (const [r, , riders] of day.trains) assert.ok(Math.max(...riders) <= day.routes[r].capacity, "a train is over its capacity");
for (const p of day.passengers) assert.ok(["exit", "giveup"].includes(p.steps.at(-1)![1]), "a followed passenger never leaves");
console.log(`${compared} minutes, ${day.trains.length} trains and ${day.passengers.length} passengers agree`);
