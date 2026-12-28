// Two cities on the same day: what the page needs to know about them, and the words for it.
import { clock, number } from "./words.ts";

export type Row = { name: string; journeys: number; before: number; after: number; change: number; given_up: number; seeds: [number, number] | []; sure: boolean };
export type City = {
  trips: number; mean: number; median: number; slowest_tenth: number; on_time_percent: number; wait: number; changes: number;
  unfinished: number; no_way: number; called_off: number; by_kind: Record<string, number>; metro: { riders: number; left_behind: number };
};
export type Answer = {
  before: City; after: City; difference: number; seeds: [number, number] | []; sure: boolean;
  finer: number | null;
  longer_by_5_percent: number; shorter_by_5_percent: number; longer_by_60: number; recovery_min: number | null;
  zones: Row[]; worst: string[]; best: string[]; ages: Row[]; kinds: Row[];
};
export type Response = "first_day" | "adapted";
export type Scenario = { id: string; name: string; group: string; trust: string; notes: string[]; responses: Partial<Record<Response, Answer>> };
export type About = { each_stands_for: number; days: number; seeds: number[]; finer_each_stands_for: number };

/** Start and length in tens of seconds, and how. */
type Trip = [start: number, takes: number, kind: number];
/** Citizen, from, to in 1/10000 degree from 121 E 24 N, the trip in the city as it was, and in the changed one if not the same. */
export type Dot = [number, number, number, number, number, Trip | null, (Trip | null)?];
export type Shown = Partial<Record<Response, { dots: Dot[]; on_the_way: [number[], number[]] }>>;

export const DAWN = 4 * 3600;
export const DUSK = 30 * 3600;
/** Minutes that count as another arrival. */
const NOTICED = 5;
/** Edges of the colour steps, in minutes per journey. The same for every scenario. */
export const STEPS = [0.5, 2, 5];

export type Mark = { lon: number; lat: number; mood: -1 | 0 | 1 };

/** Everybody under way at a time, in the city as it was (0) or the changed one (1). Later arrivals than in the other city are 1, earlier ones -1. */
export function underWay(dots: Dot[], city: 0 | 1, t: number): Mark[] {
  const out: Mark[] = [];
  for (const d of dots) {
    const before = d[5];
    const after = d.length > 6 ? d[6]! : before;
    const trip = city ? after : before;
    if (!trip) continue;
    const part = (t / 10 - trip[0]) / Math.max(1, trip[1]);
    if (part < 0 || part >= 1) continue;
    const later = city && before && after ? (after[0] + after[1] - before[0] - before[1]) / 6 : 0;
    out.push({
      lon: 121 + (d[1] + (d[3] - d[1]) * part) / 1e4,
      lat: 24 + (d[2] + (d[4] - d[2]) * part) / 1e4,
      mood: later >= NOTICED ? 1 : later <= -NOTICED ? -1 : 0,
    });
  }
  return out;
}

/** Colour step of a district: 0 when nothing is sure, else 1 to 4, negative when better. */
export function step(row: Row): number {
  if (!row.sure || Math.abs(row.change) < 0.1) return 0;
  return Math.sign(row.change) * (1 + STEPS.filter((s) => Math.abs(row.change) >= s).length);
}

/** `+1.2 分`, and no sign when it rounds to nothing. */
export function more(minutes: number): string {
  const v = Math.abs(minutes).toFixed(1);
  return v === "0.0" ? "0.0 分" : `${minutes > 0 ? "+" : "−"}${v} 分`;
}

export const responseName: Record<Response, string> = { first_day: "第一天", adapted: "適應後" };
export const kindName: Record<string, string> = { walk: "走路", bike: "YouBike", transit: "捷運與公車", car: "汽車", motorcycle: "機車" };

/** The one sentence that matters. */
export function headline(a: Answer): string {
  if (!a.sure) return "整個城市的平均看不出差別";
  return a.difference > 0 ? `平均每趟多花 ${Math.abs(a.difference).toFixed(1)} 分鐘` : `平均每趟少花 ${Math.abs(a.difference).toFixed(1)} 分鐘`;
}

export function spread(a: Answer): string {
  const finer = a.finer === null ? "" : `；換成 10% 抽樣是 ${more(a.finer)}`;
  return a.seeds.length ? `5 個種子的範圍：${more(a.seeds[0])}至 ${more(a.seeds[1])}${finer}` : "";
}

const people = (n: number) => (n >= 10_000 ? `${(n / 10_000).toFixed(1)} 萬` : `${number(n)} `);

/** Name, city as it was, changed city. */
export function facts(a: Answer): [string, string, string][] {
  const both = (name: string, f: (c: City) => string): [string, string, string] => [name, f(a.before), f(a.after)];
  const out = [
    both("平均每趟", (c) => `${c.mean.toFixed(1)} 分`),
    both("中位數", (c) => `${c.median.toFixed(1)} 分`),
    both("最慢的 10%", (c) => `${c.slowest_tenth.toFixed(1)} 分`),
    both("準時到達", (c) => `${c.on_time_percent.toFixed(1)}%`),
    both("等車（搭車的每趟）", (c) => `${c.wait.toFixed(1)} 分`),
    both("轉乘（搭車的每趟）", (c) => `${c.changes.toFixed(2)} 次`),
    ...Object.keys(kindName).map((k) => both(kindName[k], (c) => `${people(c.by_kind[k])}趟`)),
    both("捷運擠不上第一班", (c) => `${people(c.metro.left_behind)}人`),
    both("沒走完的行程", (c) => `${people(c.unfinished)}趟`),
    both("只能走 3 小時以上（不算進時間）", (c) => `${people(c.no_way)}趟`),
  ];
  if (a.after.called_off) out.push(both("不用出門的行程", (c) => `${people(c.called_off)}趟`));
  return out;
}

export function recovered(a: Answer, r: Response): string {
  if (r !== "first_day" || a.recovery_min === null) return "";
  return a.recovery_min === 0 ? "開放後，路上的人數馬上恢復平常。" : `開放後約 ${a.recovery_min} 分鐘，路上的人數才恢復平常。`;
}

export const about = (row: Row) => (row.sure ? `平均每趟 ${more(row.change)}` : "看不出確定的差別");

export const curveLabel = (t: number, before: number, after: number) => `${clock(t)} 路上有 ${people(before)}人，改變後 ${people(after)}人`;
