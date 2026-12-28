// Counts beside the page, so that drawing stays smooth.
import { Lite } from "./lite.ts";

export type Question = { id: number; stops: number[][]; headway_s: number };

let lite: Lite | null = null;
let latest = 0;

async function begin(base: string): Promise<void> {
  const get = async (name: string) => {
    const answer = await fetch(new URL(name, base));
    if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
    return answer;
  };
  const [code, town] = await Promise.all([get("city_lite.wasm"), get("town.bin.gz")]);
  const packed = new Uint8Array(await town.arrayBuffer());
  // Some servers unpack it on the way.
  const zipped = packed[0] === 0x1f && packed[1] === 0x8b;
  const bytes = zipped ? new Uint8Array(await new Response(new Blob([packed]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()) : packed;
  lite = new Lite(await WebAssembly.compile(await code.arrayBuffer()), bytes);
  const roads = Int32Array.from(lite.about.roads);
  postMessage({ ready: true, zones: lite.about.zones, roads }, { transfer: [roads.buffer] });
}

onmessage = ({ data }: MessageEvent<string | Question>) => {
  if (typeof data === "string") {
    begin(data).catch((e) => postMessage({ failed: (e as Error).message }));
    return;
  }
  latest = data.id;
  const { id, stops, headway_s } = data;
  const tell = (road_only: boolean) => {
    try {
      postMessage({ id, done: !road_only, told: lite!.ask({ stops, headway_s, road_only }) });
      return true;
    } catch (e) {
      postMessage({ id, done: true, wrong: (e as Error).message });
      return false;
    }
  };
  // The road at once; the riders only if nothing newer has come in the meantime.
  if (tell(true)) setTimeout(() => latest === id && tell(false), 0);
};
