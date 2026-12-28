// The opening question: the Bannan line is closed tomorrow morning. The words for the answer of the riders like you.
import { clock } from "./words.ts";

/** Riders a day, percent of them who meet the closure, minutes on a usual day, then the fast, middle and slow tenth with the closure (null: too few arrive), percent who give up. */
export type Slot = [riders: number, met: number, usual: number, low: number | null, middle: number | null, high: number | null, gave_up: number];
export type Commutes = { about: { slots: number[]; seeds: number; closed: { line: string; from: string; to: string } }; pairs: Record<string, Record<string, (Slot | null)[]>> };
export type Reply = { headline: string; rest: string[] };

export const districts = (c: Commutes): string[] => [...new Set([...Object.keys(c.pairs), ...Object.values(c.pairs).flatMap((to) => Object.keys(to))])].sort((a, b) => Number(b.startsWith("臺北市")) - Number(a.startsWith("臺北市")) || a.localeCompare(b, "zh-Hant-TW"));

export const span = (from: number): string => `${clock(from)}–${clock(from + 1800)}`;

export function reply(c: Commutes, home: string, work: string, slot: number): Reply {
  const s = c.pairs[home]?.[work]?.[slot];
  if (!s) return { headline: "這題答不出來", rest: ["這個時間走這段路的捷運旅客太少，模型的答案不可靠。換個時間或地區試試。"] };
  const [, met, usual, low, middle, high, gave_up] = s;
  const minutes = low === high ? `約 ${low} 分鐘` : `${low} 到 ${high} 分鐘`;
  if (!met) {
    const slower = middle! - usual >= 5 ? "走這段路的人很少碰上停駛，但改道的人會讓其他路線變擠。" : "幾乎不受影響：走這段路的人很少碰上停駛。";
    return { headline: minutes, rest: [slower, `平常約 ${usual} 分鐘。`] };
  }
  const who = met >= 100 ? "走這段路的人全都會碰上停駛。" : `每 100 個走這段路的人，有 ${met} 個會碰上停駛。`;
  // Never lead with the time of the few who got there.
  if (gave_up >= 50 || low === null) {
    return {
      headline: "多半到不了",
      rest: [who, `碰上的人裡，每 100 個有 ${gave_up} 個等太久而放棄。`, low === null ? "撐到公司的人太少，說不準要多久。" : `撐到最後的人花 ${minutes}，平常約 ${usual} 分鐘。`],
    };
  }
  return {
    headline: minutes,
    rest: [`平常約 ${usual} 分鐘。`, `${who}上面是他們花的時間。`, gave_up ? `碰上的人裡，每 100 個有 ${gave_up} 個等太久而放棄，沒有算進時間。` : "碰上的人最後幾乎都到得了。"],
  };
}
