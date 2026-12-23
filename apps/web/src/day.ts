// The day as the simulator wrote it, and where everything is at a given second.

export type Step = [time: number, kind: string, about: number];
export interface Route {
  line: number;
  capacity: number;
  stops: number[];
  /** Seconds after the start of the train. */
  arrive: number[];
  dwell: number[];
}
export interface Story {
  from: number;
  to: number;
  steps: Step[];
}
export interface DayFile {
  format: number;
  first_minute: number;
  lines: { id: string; name: string }[];
  stations: [name: string, lon: number, lat: number][];
  routes: Route[];
  trains: [route: number, start: number, riders: number[]][];
  waiting_steps: number[][];
  inside: number[];
  aboard: number[];
  passengers: Story[];
  report: { people: number; gave_up: number; left_behind_people: number; trip_s: { mean: number }; wait_s: { mean: number } };
}

export interface Day extends DayFile {
  /** People waiting, per station and minute. */
  waiting: number[][];
  first: number;
  last: number;
}

export interface TrainNow {
  id: number;
  route: Route;
  /** Between stop `leg` and the next one; `part` is 0 while standing at stop `leg`. */
  leg: number;
  part: number;
  riders: number;
}

export function open(file: DayFile): Day {
  if (file.format !== 1) throw new Error(`replay format ${file.format} is not supported`);
  const waiting = file.waiting_steps.map((steps) => {
    let n = 0;
    return steps.map((d) => (n += d));
  });
  const first = file.first_minute * 60;
  return { ...file, waiting, first, last: first + (file.inside.length - 1) * 60 };
}

export function minuteIndex(day: Day, t: number): number {
  return Math.min(day.inside.length - 1, Math.max(0, Math.floor(t / 60) - day.first_minute));
}

export function trainAt(day: Day, id: number, t: number): TrainNow | null {
  const [r, start, riders] = day.trains[id];
  const route = day.routes[r];
  const at = t - start;
  const end = route.arrive.length - 1;
  if (at < 0 || at >= route.arrive[end]) return null;
  let leg = 0;
  while (at >= route.arrive[leg + 1]) leg++;
  const leaves = route.arrive[leg] + route.dwell[leg];
  const part = at < leaves ? 0 : (at - leaves) / (route.arrive[leg + 1] - leaves);
  return { id, route, leg, part, riders: riders[leg] };
}

export function trainsAt(day: Day, t: number): TrainNow[] {
  const out: TrainNow[] = [];
  for (let id = 0; id < day.trains.length; id++) {
    const now = trainAt(day, id, t);
    if (now) out.push(now);
  }
  return out;
}

export interface LineNow {
  trains: number;
  riders: number;
  /** Riders of the fullest train, as a part of its capacity. */
  fullest: number;
}

export function linesAt(day: Day, trains: TrainNow[]): LineNow[] {
  const out = day.lines.map(() => ({ trains: 0, riders: 0, fullest: 0 }));
  for (const t of trains) {
    const l = out[t.route.line];
    l.trains++;
    l.riders += t.riders;
    l.fullest = Math.max(l.fullest, t.riders / t.route.capacity);
  }
  return out;
}

/** Where a followed passenger is: at a station, on a train, or not in the system. */
export function whereabouts(story: Story, t: number): { station: number } | { train: number } | null {
  let last: Step | undefined;
  for (const s of story.steps) if (s[0] <= t) last = s;
  if (!last || last[1] === "exit" || last[1] === "giveup") return null;
  if (last[1] === "board") return { train: last[2] };
  if (last[1] !== "full") return { station: last[2] };
  // Left behind by a full train: still where the wait began.
  for (const s of story.steps) if (s[0] <= t && s[1] === "wait") last = s;
  return { station: last[2] };
}
