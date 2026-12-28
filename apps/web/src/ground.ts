// The map under a line being designed: streets, the metro, and the line with its stops.
import type { Metres } from "./line.ts";
import { COLOURS } from "./map.ts";

type Lines = { line: string; stations: number[] }[];

const GROUND = "#0c0f0e";
const LAND = "#171c1a";
const BORDER = "#36403c";
const STREET = "#3a4540";
const LABEL = "#c9cfca";
export const NEW = "#fff6e5";

export class Ground {
  private ctx: CanvasRenderingContext2D;
  private canvas: HTMLCanvasElement;
  private districts: { name: string; at: Metres; path: Path2D }[];
  private stations: { name: string; at: Metres }[];
  private lines: Lines;
  private streets = new Path2D();
  private width = 0;
  private height = 0;
  /** Pixels per metre, and the metres in the middle of the view. */
  private scale = 0;
  private centre: Metres = [2_500, 4_500];

  constructor(canvas: HTMLCanvasElement, districts: { name: string; at: Metres; rings: Metres[][] }[], stations: { name: string; at: Metres }[], lines: Lines) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
    this.stations = stations;
    this.lines = lines;
    this.districts = districts.map(({ name, at, rings }) => {
      const path = new Path2D();
      for (const ring of rings) {
        ring.forEach(([x, y], i) => (i ? path.lineTo(x, y) : path.moveTo(x, y)));
        path.closePath();
      }
      return { name, at, path };
    });
  }

  /** From and to, metres east and north, one after the other. */
  setStreets(all: Int32Array): void {
    for (let i = 0; i < all.length; i += 4) {
      this.streets.moveTo(all[i], all[i + 1]);
      this.streets.lineTo(all[i + 2], all[i + 3]);
    }
  }

  resize(): void {
    const ratio = window.devicePixelRatio || 1;
    [this.width, this.height] = [this.canvas.clientWidth, this.canvas.clientHeight];
    [this.canvas.width, this.canvas.height] = [this.width * ratio, this.height * ratio];
    this.scale ||= Math.min(this.width, this.height) / 13_000;
  }

  toScreen([x, y]: Metres): Metres {
    return [(x - this.centre[0]) * this.scale + this.width / 2, (this.centre[1] - y) * this.scale + this.height / 2];
  }

  toMetres(x: number, y: number): Metres {
    return [Math.round((x - this.width / 2) / this.scale + this.centre[0]), Math.round(this.centre[1] - (y - this.height / 2) / this.scale)];
  }

  middle(): Metres {
    return [Math.round(this.centre[0]), Math.round(this.centre[1])];
  }

  pan(dx: number, dy: number): void {
    const keep = (v: number) => Math.max(-35_000, Math.min(35_000, v));
    this.centre = [keep(this.centre[0] - dx / this.scale), keep(this.centre[1] + dy / this.scale)];
  }

  zoom(factor: number, x = this.width / 2, y = this.height / 2): void {
    const next = Math.max(0.008, Math.min(0.5, this.scale * factor));
    const [dx, dy] = [x - this.width / 2, y - this.height / 2];
    this.centre = [this.centre[0] + dx / this.scale - dx / next, this.centre[1] - dy / this.scale + dy / next];
    this.scale = next;
  }

  /** Shows all of these. */
  fit(all: readonly Metres[]): void {
    const [xs, ys] = [all.map((p) => p[0]), all.map((p) => p[1])];
    const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
    this.centre = [(x0 + x1) / 2, (y0 + y1) / 2];
    this.scale = Math.max(0.008, Math.min(0.12, (this.width - 120) / (x1 - x0 || 1), (this.height - 220) / (y1 - y0 || 1)));
  }

  /** The stop within reach of a finger. */
  stopAt(x: number, y: number, stops: readonly Metres[]): number {
    let [best, near] = [-1, 18];
    stops.forEach((s, i) => {
      const [sx, sy] = this.toScreen(s);
      const d = Math.hypot(sx - x, sy - y);
      if (d < near) [best, near] = [i, d];
    });
    return best;
  }

  onLine(x: number, y: number, road: readonly Metres[]): boolean {
    for (let i = 1; i < road.length; i++) {
      const [[ax, ay], [bx, by]] = [this.toScreen(road[i - 1]), this.toScreen(road[i])];
      const [dx, dy] = [bx - ax, by - ay];
      const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
      if (Math.hypot(ax + t * dx - x, ay + t * dy - y) < 9) return true;
    }
    return false;
  }

  draw(stops: readonly Metres[], road: readonly Metres[], back: readonly Metres[], chosen: number, aim: boolean): void {
    const { ctx } = this;
    const ratio = window.devicePixelRatio || 1;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = GROUND;
    ctx.fillRect(0, 0, this.width, this.height);
    ctx.save();
    ctx.translate(this.width / 2, this.height / 2);
    ctx.scale(this.scale, -this.scale);
    ctx.translate(-this.centre[0], -this.centre[1]);
    ctx.fillStyle = LAND;
    for (const d of this.districts) ctx.fill(d.path);
    ctx.lineWidth = Math.min(2, 0.5 + this.scale * 12) / this.scale;
    ctx.strokeStyle = STREET;
    ctx.stroke(this.streets);
    ctx.lineWidth = 1 / this.scale;
    ctx.strokeStyle = BORDER;
    for (const d of this.districts) ctx.stroke(d.path);
    ctx.restore();
    ctx.lineJoin = ctx.lineCap = "round";
    const way = (all: readonly Metres[]) => {
      ctx.beginPath();
      all.forEach((p, i) => (i ? ctx.lineTo(...this.toScreen(p)) : ctx.moveTo(...this.toScreen(p))));
    };
    ctx.globalAlpha = 0.6;
    ctx.lineWidth = 3;
    for (const l of this.lines) {
      way(l.stations.map((s) => this.stations[s].at));
      ctx.strokeStyle = COLOURS[l.line] ?? LABEL;
      ctx.setLineDash(l.line === "Y" ? [7, 6] : []);
      ctx.stroke();
    }
    ctx.setLineDash([]);
    ctx.globalAlpha = 1;
    for (const s of this.stations) {
      ctx.beginPath();
      ctx.arc(...this.toScreen(s.at), 2.5, 0, 7);
      ctx.fillStyle = GROUND;
      ctx.strokeStyle = LABEL;
      ctx.lineWidth = 1;
      ctx.fill();
      ctx.stroke();
    }
    this.labels(stops);
    // The way back first and thinner: mostly the other side of the same road.
    for (const [all, wide] of [[back, 2], [road, 5]] as const) {
      way(all);
      ctx.strokeStyle = GROUND;
      ctx.lineWidth = wide + 3;
      ctx.stroke();
      ctx.strokeStyle = NEW;
      ctx.lineWidth = wide;
      ctx.stroke();
    }
    ctx.font = "500 12px system-ui, sans-serif";
    [ctx.textAlign, ctx.textBaseline] = ["center", "middle"];
    const crowded = stops.some((s, i) => i > 0 && Math.hypot(...sub(this.toScreen(s), this.toScreen(stops[i - 1]))) < 22);
    stops.forEach((s, i) => {
      const [x, y] = this.toScreen(s);
      const small = crowded && i !== chosen && i > 0 && i < stops.length - 1;
      ctx.beginPath();
      ctx.arc(x, y, small ? 5 : 10, 0, 7);
      ctx.fillStyle = i === chosen ? NEW : GROUND;
      ctx.strokeStyle = NEW;
      ctx.lineWidth = 2;
      ctx.fill();
      ctx.stroke();
      if (small) return;
      ctx.fillStyle = i === chosen ? GROUND : NEW;
      ctx.fillText(String(i + 1), x, y + 0.5);
    });
    ctx.textAlign = "start";
    if (aim) {
      const [x, y] = [this.width / 2, this.height / 2];
      ctx.strokeStyle = NEW;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
        ctx.moveTo(x + dx * 5, y + dy * 5);
        ctx.lineTo(x + dx * 14, y + dy * 14);
      }
      ctx.stroke();
    }
  }

  private labels(stops: readonly Metres[]): void {
    const { ctx } = this;
    ctx.font = '13px "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif';
    ctx.textBaseline = "middle";
    ctx.textAlign = "center";
    const taken = stops.map((s) => this.toScreen(s)).map(([x, y]) => [x - 12, y - 12, x + 12, y + 12]);
    // The title of the page.
    taken.push([0, 0, 130, 56]);
    const put = (name: string, x: number, y: number, colour: string) => {
      const w = ctx.measureText(name).width / 2;
      const box = [x - w - 3, y - 9, x + w + 3, y + 9];
      if (box[0] < 0 || box[2] > this.width || box[1] < 0 || box[3] > this.height) return;
      if (taken.some((t) => box[0] < t[2] && t[0] < box[2] && box[1] < t[3] && t[1] < box[3])) return;
      taken.push(box);
      ctx.strokeStyle = GROUND;
      ctx.lineWidth = 3;
      ctx.strokeText(name, x, y);
      ctx.fillStyle = colour;
      ctx.fillText(name, x, y);
    };
    // Near: stations. Far: districts.
    if (this.scale > 0.05) for (const s of this.stations) put(s.name, this.toScreen(s.at)[0], this.toScreen(s.at)[1] - 14, LABEL);
    for (const d of this.districts) put(d.name.slice(3, -1), ...this.toScreen(d.at), "#8d9892");
  }
}

const sub = (a: Metres, b: Metres): Metres => [a[0] - b[0], a[1] - b[1]];
