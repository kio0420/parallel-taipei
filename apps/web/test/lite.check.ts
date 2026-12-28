// Run after `npm run data`: the browser's build of the quick guess, with the real town.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { read, type Told } from "../src/line.ts";
import { Lite } from "../src/lite.ts";

const file = (name: string) => readFileSync(new URL(`../public/data/lite/${name}`, import.meta.url));
const lite = new Lite(new WebAssembly.Module(file("city_lite.wasm")), gunzipSync(file("town.bin.gz")));
assert.ok(lite.about.zones >= 300 && lite.about.zones <= 500 && lite.about.roads.length > 100_000);
const about = JSON.parse(file("about.json").toString());
const line = read(JSON.stringify(about.example));
const ask = (headway_s: number, road_only = false) => lite.ask({ stops: line.stops, headway_s, road_only }) as Told;
const begin = performance.now();
const told = ask(line.headway * 60);
const seconds = (performance.now() - begin) / 1000;
assert.ok(told.riders! > 0 && told.riders === ask(line.headway * 60).riders, "the same question has the same answer");
assert.ok(ask(1_800).riders! < told.riders!, "fewer buses, fewer riders");
assert.ok(ask(1_800).buses < told.buses);
assert.equal(ask(600, true).riders, undefined);
assert.equal(told.boarding!.length, line.stops.length);
assert.ok(told.routes.every(([r]) => about.routes[r]));
assert.throws(() => lite.ask({ stops: line.stops.slice(0, 1), headway_s: 600, road_only: false }), /2 to 60/);
assert.equal(ask(line.headway * 60).riders, told.riders, "a refused question changes nothing");
console.log(`${told.riders} riders on the example, guessed in ${seconds.toFixed(2)} s`);
