// A bus line being designed: its stops, what the quick guess says of it, and the file for the full model.

/** Metres east and north of 121.5° E, 25° N, as in the model. */
export type Metres = [x: number, y: number];
export type Degrees = [lon: number, lat: number];

/** What crates/city-lite says of a line; without riders while it is still counting. */
export type Told = {
  metres: [number, number];
  /** By time of day: out and back. */
  minutes: [number, number][];
  /** Out and back, by time of day, between stops. */
  seconds: [number[][], number[][]];
  buses: number;
  covered_percent: number;
  /** Number of a route and percent of the line it covers. */
  routes: [number, number][];
  road: [Metres[], Metres[]];
  riders?: number;
  by_period?: number[];
  /** Otherwise by car or motorcycle, on foot or by bike, by metro or other buses. */
  instead?: [number, number, number];
  boarding?: number[];
  fullest?: number[];
};

/** How far the quick guess was off for lines the full model has seen: data/results/lite.json. */
export type Range = { low: number; high: number; lines: number };

export const MOST_STOPS = 40;
export const HEADWAYS = [3, 5, 8, 10, 12, 15, 20, 30];
/** Seats and standing room of an ordinary city bus (A73). */
export const ROOM = 60;
export const PERIODS = ["清晨", "早上尖峰", "白天", "傍晚尖峰", "晚上"];

export const toMetres = ([lon, lat]: Degrees): Metres => [Math.trunc((lon - 121.5) * 100_900), Math.trunc((lat - 25) * 110_900)];
export const toDegrees = ([x, y]: Metres): Degrees => [121.5 + x / 100_900, 25 + y / 110_900];

/** The stops at one moment. Never changed, only replaced, so that every step can be undone. */
export type Stops = readonly Metres[];

export function add(stops: Stops, at: Metres): Stops {
  return stops.length < MOST_STOPS ? [...stops, at] : stops;
}

export function move(stops: Stops, i: number, at: Metres): Stops {
  return stops.map((s, k) => (k === i ? at : s));
}

export function remove(stops: Stops, i: number): Stops {
  return stops.filter((_, k) => k !== i);
}

/** Puts a stop between the two whose leg passes nearest, for a click on the line itself. */
export function between(stops: Stops, at: Metres): Stops {
  if (stops.length >= MOST_STOPS || stops.length < 2) return add(stops, at);
  const away = (a: Metres, b: Metres) => {
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    const t = Math.max(0, Math.min(1, ((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
    return Math.hypot(a[0] + t * dx - at[0], a[1] + t * dy - at[1]);
  };
  let best = 0;
  for (let i = 1; i < stops.length - 1; i++) if (away(stops[i], stops[i + 1]) < away(stops[best], stops[best + 1])) best = i;
  return [...stops.slice(0, best + 1), at, ...stops.slice(best + 1)];
}

const number = (n: number) => Math.round(n).toLocaleString("en-US");

/** Two digits are more than the guess is worth. */
export function rough(n: number): string {
  if (n < 10) return "不到 10";
  const unit = 10 ** Math.max(1, Math.floor(Math.log10(n)) - 1);
  return number(Math.round(n / unit) * unit);
}

export function headline(t: Told): string {
  return t.riders === undefined ? "計算乘客中…" : t.riders < 10 ? "幾乎沒有人搭" : `一天約 ${rough(t.riders)} 人次`;
}

export function spread(t: Told, r: Range): string {
  if (!t.riders || t.riders < 10) return "";
  return `可能是 ${rough(t.riders * r.low)} 到 ${rough(t.riders * r.high)} 人次。`;
}

export function facts(t: Told): [string, string][] {
  const [, out, , home] = t.minutes;
  return [
    ["早上尖峰，去程／回程", `${out[0]}／${out[1]} 分`],
    ["傍晚尖峰，去程／回程", `${home[0]}／${home[1]} 分`],
    ["需要車輛", `${t.buses} 輛`],
    ["單程長度", `${(t.metres[0] / 1000).toFixed(1)} 公里`],
    ["和既有公車重疊", `${t.covered_percent}%`],
  ];
}

/** Those who gave something else up, in percent of the riders. */
export function origins(t: Told): [string, string][] {
  if (!t.instead || !t.riders || t.riders < 10) return [];
  const names = ["開車或騎機車", "走路或騎 YouBike", "搭捷運或其他公車"];
  return names.map((n, i) => [n, `${Math.round((100 * t.instead![i]) / t.riders!)}%`]);
}

/** Problems a planner would want to know of. */
export function warnings(t: Told): string[] {
  const out = [];
  const full = (t.fullest ?? []).flatMap((n, i) => (n > ROOM ? [PERIODS[i]] : []));
  if (full.length) out.push(`${full.join("、")}平均每班超過 ${ROOM} 人，坐不下。估計沒有扣掉擠不上車的人，實際會更少。`);
  const long = t.road[0].length > 1 && t.metres[0] > 2.5 * Math.hypot(t.road[0][0][0] - t.road[0].at(-1)![0], t.road[0][0][1] - t.road[0].at(-1)![1]);
  if (long && t.metres[0] > 2000) out.push("這條線繞得很遠，兩端的人可能寧願搭別的車。");
  return out;
}

const six = (v: number) => Math.round(v * 1e6) / 1e6;

/** The scenario file for `city-cli day --scenarios`. The times go along, so that both models drive the same bus. */
export function scenario(name: string, stops: Stops, headway: number, t: Told): object {
  return {
    id: "my_bus",
    name,
    group: "新增",
    trust: "僅看方向",
    base: "weekday_v1",
    event: { type: "new_bus", stops: stops.map((s) => toDegrees(s).map(six)), headway_min: headway, out: t.seconds[0], back: t.seconds[1] },
    responses: ["adapted"],
    notes: ["在網頁上設計的公車路線。去程與回程停同樣的站，全天班距相同。"],
  };
}

/** Stops and headway of such a file, or why it is none. */
export function read(text: string): { stops: Stops; headway: number; name: string } {
  let v;
  try {
    v = JSON.parse(text);
  } catch {
    throw new Error("這不是情境檔");
  }
  const e = v?.event;
  const place = (p: unknown): p is Degrees => Array.isArray(p) && p.length === 2 && p.every(Number.isFinite) && Math.abs(p[0] - 121.6) < 0.5 && Math.abs(p[1] - 25) < 0.5;
  if (e?.type !== "new_bus" || !Array.isArray(e.stops) || !e.stops.every(place)) throw new Error("檔案裡沒有新公車路線");
  if (e.stops.length < 2 || e.stops.length > MOST_STOPS) throw new Error(`路線要有 2 到 ${MOST_STOPS} 站`);
  if (!HEADWAYS.includes(e.headway_min)) throw new Error(`班距只能是 ${HEADWAYS.join("、")} 分鐘`);
  return { stops: e.stops.map(toMetres), headway: e.headway_min, name: typeof v.name === "string" ? v.name.slice(0, 40) : "我的公車" };
}
