// Text made from events and templates.
import type { Day, Step, Story } from "./day.ts";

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
