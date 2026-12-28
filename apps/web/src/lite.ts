// Talks to crates/city-lite, compiled to WebAssembly. Used by the worker and by the tests.
type Doors = { memory: WebAssembly.Memory; room(n: number): number; answer(): number; open(): number; ask(): number };

export class Lite {
  /** What the town says of itself. */
  readonly about: { zones: number; periods: [number, number][]; roads: number[] };
  private doors: Doors;

  constructor(module: WebAssembly.Module, town: Uint8Array) {
    this.doors = new WebAssembly.Instance(module).exports as unknown as Doors;
    this.about = this.say(town, "open") as Lite["about"];
  }

  private say(bytes: Uint8Array, door: "open" | "ask"): unknown {
    const { doors } = this;
    // The memory may move when it grows, so look at it anew each time.
    const at = doors.room(bytes.length);
    new Uint8Array(doors.memory.buffer, at, bytes.length).set(bytes);
    const long = doors[door]();
    const found = JSON.parse(new TextDecoder().decode(new Uint8Array(doors.memory.buffer, doors.answer(), long)));
    if (found.error) throw new Error(found.error);
    return found;
  }

  ask(question: { stops: readonly (readonly number[])[]; headway_s: number; road_only: boolean }): unknown {
    return this.say(new TextEncoder().encode(JSON.stringify(question)), "ask");
  }
}
