// Text made from events and templates.
import type { Day, Step, Story } from "./day.ts";

export type Target = { metric: string; aim: string; what: string; result: string; label: string; why: string };
export type Other = { what: string; model: string; real: string; note: string };

/** How many aims were missed, and how many nobody can check. */
export function tally(targets: Target[]): string {
  const count = (label: string) => targets.filter((t) => t.label === label).length;
  return `哪些目標沒有達到？（${count("未達標")} 項未達標，${count("未驗證")} 項無法驗證）`;
}

/** Bold beginning and the rest of an entry. */
export const aboutTarget = (t: Target): [string, string] => [`${t.label}：${t.metric}`, `${t.what}。結果${/^[\d.]/.test(t.result) ? " " : ""}${t.result}，目標是${t.aim}。${t.why}`];
export const aboutOther = (o: Other): [string, string] => [o.what, `模型：${o.model}。實際或目標：${o.real}。${o.note}`];

export function clock(t: number): string {
  const m = Math.floor(t / 60);
  return `${String(Math.floor(m / 60) % 24).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}

export const number = (n: number) => Math.round(n).toLocaleString("en-US");

export const minutes = (s: number) => `${Math.max(1, Math.round(s / 60))} 分鐘`;

export const station = (day: Day, s: number) => day.stations[s][0];

/** The line and the end it is heading for. */
export function heading(day: Day, train: number): string {
  const route = day.routes[day.trains[train][0]];
  return `${day.lines[route.line].name}往${station(day, route.stops[route.stops.length - 1])}`;
}

function sentence(day: Day, [, kind, about]: Step): string {
  switch (kind) {
    case "enter":
      return `從${station(day, about)}進站`;
    case "wait":
      return `在${station(day, about)}月台候車`;
    case "change":
      return `前往${station(day, about)}的另一個月台`;
    case "board":
      return `搭上${heading(day, about)}`;
    case "full":
      return `${heading(day, about)}滿載，等下一班`;
    case "alight":
      return `在${station(day, about)}下車`;
    case "exit":
      return `從${station(day, about)}出站`;
    case "giveup":
      return `已經沒有車可到目的地，從${station(day, about)}離開`;
    default:
      return kind;
  }
}

export function tell(day: Day, story: Story): { time: number; text: string }[] {
  // Changing on one platform takes no time: walking there and waiting there would say it twice.
  return story.steps
    .filter((s, i, all) => !(s[1] === "change" && all[i + 1]?.[1] === "wait" && all[i + 1][0] === s[0]))
    .map((s) => ({ time: s[0], text: sentence(day, s) }));
}
