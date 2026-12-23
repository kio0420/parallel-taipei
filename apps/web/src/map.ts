// The map: districts, lines, stations with waiting people, and trains.
import type { Day, TrainNow } from "./day.ts";

/** The operator's line colours, with orange and yellow moved apart. Yellow is also dashed. */
export const COLOURS: Record<string, string> = { BR: "#b3813f", R: "#e3383f", G: "#0a9566", O: "#f58a1f", BL: "#2f86e0", Y: "#ffe866" };
const GROUND = "#0c0f0e";
const LAND = "#171c1a";
const BORDER = "#2a322f";
const PEOPLE = "#fff6e5";
const LABEL = "#c9cfca";

export type Spot = [x: number, y: number];
export interface Scene {
  trains: TrainNow[];
  waiting: (station: number) => number;
  /** A station or train to ring. */
  marked: { station: number } | { train: number } | null;
}

export class CityMap {
  private ctx: CanvasRenderingContext2D;
  private land = new Path2D();
  private spots: Spot[];
  private hubs: Set<number>;
  private box: [number, number, number, number];
  /** Pixels per unit, and where the middle of the view is. */
  private scale = 1;
  private centre: Spot = [0, 0];
  private fitted = 1;
  private width = 0;
  private height = 0;

  private canvas: HTMLCanvasElement;
  private day: Day;

  constructor(canvas: HTMLCanvasElement, day: Day, rings: Spot[][]) {
    this.canvas = canvas;
    this.day = day;
    this.ctx = canvas.getContext("2d")!;
    // Degrees to a flat square grid; the area is small enough.
    const squeeze = Math.cos((25.05 * Math.PI) / 180);
    const flat = ([lon, lat]: Spot): Spot => [(lon - 121.5) * squeeze * 1000, (25.05 - lat) * 1000];
    for (const ring of rings) {
      ring.map(flat).forEach(([x, y], i) => (i ? this.land.lineTo(x, y) : this.land.moveTo(x, y)));
      this.land.closePath();
    }
    this.spots = day.stations.map(([, lon, lat]) => flat([lon, lat]));
    const lines = day.stations.map(() => new Set<number>());
    const ends = new Set<number>();
    for (const r of day.routes) {
      r.stops.forEach((s) => lines[s].add(r.line));
      ends.add(r.stops[0]);
    }
    this.hubs = new Set([...day.stations.keys()].filter((s) => lines[s].size > 1 || ends.has(s)));
    const xs = this.spots.map((p) => p[0]);
    const ys = this.spots.map((p) => p[1]);
    this.box = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  }

  /** `top` is the height taken by the title. */
  resize(top: number): void {
    const ratio = window.devicePixelRatio || 1;
    this.width = this.canvas.clientWidth;
    this.height = this.canvas.clientHeight;
    this.canvas.width = this.width * ratio;
    this.canvas.height = this.height * ratio;
    const [x0, y0, x1, y1] = this.box;
    this.fitted = Math.min((this.width - 70) / (x1 - x0), (this.height - 60 - top) / (y1 - y0));
    this.scale = this.fitted;
    this.centre = [(x0 + x1) / 2, (y0 + y1) / 2 - top / 2 / this.scale];
  }

  private toScreen([x, y]: Spot): Spot {
    return [(x - this.centre[0]) * this.scale + this.width / 2, (y - this.centre[1]) * this.scale + this.height / 2];
  }

  pan(dx: number, dy: number): void {
    this.centre = [this.centre[0] - dx / this.scale, this.centre[1] - dy / this.scale];
  }

  zoom(factor: number, x = this.width / 2, y = this.height / 2): void {
    const next = Math.min(this.fitted * 12, Math.max(this.fitted * 0.8, this.scale * factor));
    const [dx, dy] = [x - this.width / 2, y - this.height / 2];
    this.centre = [this.centre[0] + dx / this.scale - dx / next, this.centre[1] + dy / this.scale - dy / next];
    this.scale = next;
  }

  private trainSpot(t: TrainNow): Spot {
    const [ax, ay] = this.toScreen(this.spots[t.route.stops[t.leg]]);
    const [bx, by] = this.toScreen(this.spots[t.route.stops[t.leg + 1]]);
    // Keep right, so the two directions do not cover each other.
    const long = Math.hypot(bx - ax, by - ay) || 1;
    const side = Math.min(5, 1.6 + this.scale / this.fitted);
    return [ax + (bx - ax) * t.part - ((by - ay) / long) * side, ay + (by - ay) * t.part + ((bx - ax) / long) * side];
  }

  /** The nearest train or station within reach of a finger. */
  hit(x: number, y: number, trains: TrainNow[]): { station: number } | { train: number } | null {
    let best: { station: number } | { train: number } | null = null;
    let near = 16;
    this.spots.forEach((p, station) => {
      const [sx, sy] = this.toScreen(p);
      const d = Math.hypot(sx - x, sy - y);
      if (d < near) [near, best] = [d, { station }];
    });
    for (const t of trains) {
      const [tx, ty] = this.trainSpot(t);
      const d = Math.hypot(tx - x, ty - y);
      if (d < near - 4) [near, best] = [d + 4, { train: t.id }];
    }
    return best;
  }

  draw(scene: Scene): void {
    const { ctx } = this;
    const ratio = window.devicePixelRatio || 1;
    const zoomed = this.scale / this.fitted;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = GROUND;
    ctx.fillRect(0, 0, this.width, this.height);

    ctx.save();
    ctx.translate(this.width / 2, this.height / 2);
    ctx.scale(this.scale, this.scale);
    ctx.translate(-this.centre[0], -this.centre[1]);
    ctx.fillStyle = LAND;
    ctx.fill(this.land);
    ctx.lineWidth = 1 / this.scale;
    ctx.strokeStyle = BORDER;
    ctx.stroke(this.land);
    ctx.restore();

    ctx.lineJoin = ctx.lineCap = "round";
    const thick = Math.min(6, 2 + zoomed * 0.6);
    for (const r of this.day.routes) {
      const id = this.day.lines[r.line].id;
      ctx.beginPath();
      r.stops.forEach((s, i) => (i ? ctx.lineTo(...this.toScreen(this.spots[s])) : ctx.moveTo(...this.toScreen(this.spots[s]))));
      ctx.strokeStyle = COLOURS[id];
      ctx.lineWidth = thick;
      ctx.setLineDash(id === "Y" ? [thick * 2.2, thick * 1.8] : []);
      ctx.globalAlpha = 0.5;
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
    ctx.setLineDash([]);

    const grow = Math.min(2.2, Math.sqrt(zoomed)) * Math.min(1, this.height / 700 + 0.25);
    this.spots.forEach((p, s) => {
      const [x, y] = this.toScreen(p);
      const radius = Math.sqrt(scene.waiting(s)) * 0.75 * grow;
      if (radius > 1) {
        ctx.fillStyle = PEOPLE;
        ctx.globalAlpha = 0.26;
        ctx.beginPath();
        ctx.arc(x, y, radius + 2, 0, 7);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      ctx.fillStyle = GROUND;
      ctx.strokeStyle = LABEL;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(x, y, this.hubs.has(s) ? 2.8 : 1.8, 0, 7);
      ctx.fill();
      ctx.stroke();
    });

    for (const t of scene.trains) {
      const [x, y] = this.trainSpot(t);
      ctx.beginPath();
      ctx.arc(x, y, (1.8 + Math.sqrt(t.riders) * 0.11) * grow, 0, 7);
      ctx.fillStyle = COLOURS[this.day.lines[t.route.line].id];
      ctx.strokeStyle = GROUND;
      ctx.lineWidth = 3;
      ctx.stroke();
      ctx.fill();
      ctx.beginPath();
      ctx.arc(x, y, Math.sqrt(t.riders) * 0.07 * grow, 0, 7);
      ctx.fillStyle = PEOPLE;
      ctx.fill();
    }

    this.labels(zoomed);

    if (scene.marked) {
      const m = scene.marked;
      const train = "train" in m ? scene.trains.find((t) => t.id === m.train) : undefined;
      const at = "station" in m ? this.toScreen(this.spots[m.station]) : train && this.trainSpot(train);
      if (at) {
        ctx.beginPath();
        ctx.arc(...at, 13, 0, 7);
        ctx.strokeStyle = PEOPLE;
        ctx.lineWidth = 2.5;
        ctx.stroke();
      }
    }
  }

  /** Names where there is room: line ends and changes first, all of them when zoomed in. */
  private labels(zoomed: number): void {
    const { ctx } = this;
    ctx.font = '13px "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif';
    ctx.textBaseline = "middle";
    const taken: [number, number, number, number][] = [];
    const order = [...this.spots.keys()].filter((s) => this.hubs.has(s) || zoomed > 2).sort((a, b) => Number(this.hubs.has(b)) - Number(this.hubs.has(a)));
    for (const s of order) {
      const [x, y] = this.toScreen(this.spots[s]);
      if (x < -50 || y < -20 || x > this.width + 50 || y > this.height + 20) continue;
      const name = this.day.stations[s][0];
      const w = ctx.measureText(name).width;
      for (const left of [x + 9, x - 9 - w]) {
        const box: [number, number, number, number] = [left - 3, y - 9, left + w + 3, y + 9];
        if (box[0] < 0 || box[2] > this.width || taken.some((t) => box[0] < t[2] && t[0] < box[2] && box[1] < t[3] && t[1] < box[3])) continue;
        taken.push(box);
        ctx.strokeStyle = GROUND;
        ctx.lineWidth = 4;
        ctx.strokeText(name, left, y);
        ctx.fillStyle = LABEL;
        ctx.fillText(name, left, y);
        break;
      }
    }
  }
}
