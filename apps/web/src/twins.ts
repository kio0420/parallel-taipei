// One map, two cities: the one as it was on the left of the divider, the changed one on the right.
import { step, type Mark, type Row } from "./cities.ts";

export type Spot = [x: number, y: number];
export type Districts = Record<string, { at: Spot; rings: Spot[][] }>;

const GROUND = "#0c0f0e";
const LAND = "#171c1a";
const BORDER = "#36403c";
const LABEL = "#c9cfca";
export const PEOPLE = "#fff6e5";
/** Longer and shorter ways: light to strong. */
export const WORSE = ["#2b2118", "#47301a", "#6b4413", "#945a0c"];
export const BETTER = ["#182431", "#1f3a57", "#25527f", "#2b6aab"];
export const LATE = "#d97f12";
export const EARLY = "#3b8ae6";

export function tint(row: Row | undefined): string {
  const s = row ? step(row) : 0;
  return s > 0 ? WORSE[s - 1] : s < 0 ? BETTER[-s - 1] : LAND;
}

export class Twins {
  /** Where the divider is, from 0 to 1. */
  part = 0.5;
  private ctx: CanvasRenderingContext2D;
  private shapes: { name: string; path: Path2D; at: Spot }[];
  private width = 0;
  private height = 0;
  private scale = 1;
  private centre: Spot = [0, 0];
  private canvas: HTMLCanvasElement;

  constructor(canvas: HTMLCanvasElement, districts: Districts) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
    this.shapes = Object.entries(districts).map(([name, d]) => {
      const path = new Path2D();
      for (const ring of d.rings) {
        ring.map(this.flat).forEach(([x, y], i) => (i ? path.lineTo(x, y) : path.moveTo(x, y)));
        path.closePath();
      }
      return { name, path, at: this.flat(d.at) };
    });
  }

  private flat([lon, lat]: Spot): Spot {
    return [(lon - 121.5) * Math.cos((25.05 * Math.PI) / 180) * 1000, (25.05 - lat) * 1000];
  }

  /** `wide`: both cities whole, instead of where most people live. `top`: height of the title. */
  resize(wide: boolean, top: number): void {
    const ratio = window.devicePixelRatio || 1;
    [this.width, this.height] = [this.canvas.clientWidth, this.canvas.clientHeight];
    [this.canvas.width, this.canvas.height] = [this.width * ratio, this.height * ratio];
    const [x0, y0] = this.flat(wide ? [121.28, 25.3] : [121.36, 25.19]);
    const [x1, y1] = this.flat(wide ? [122.01, 24.67] : [121.66, 24.94]);
    this.scale = Math.min((this.width - 24) / (x1 - x0), (this.height - 24 - top) / (y1 - y0));
    this.centre = [(x0 + x1) / 2, (y0 + y1) / 2 - top / 2 / this.scale];
  }

  private toScreen([x, y]: Spot): Spot {
    return [(x - this.centre[0]) * this.scale + this.width / 2, (y - this.centre[1]) * this.scale + this.height / 2];
  }

  district(x: number, y: number): string | null {
    const at: Spot = [(x - this.width / 2) / this.scale + this.centre[0], (y - this.height / 2) / this.scale + this.centre[1]];
    this.ctx.setTransform(1, 0, 0, 1, 0, 0);
    return this.shapes.find((s) => this.ctx.isPointInPath(s.path, ...at))?.name ?? null;
  }

  draw(before: Mark[], after: Mark[], rows: Map<string, Row>, chosen: string | null): void {
    const { ctx } = this;
    const ratio = window.devicePixelRatio || 1;
    const middle = this.part * this.width;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = GROUND;
    ctx.fillRect(0, 0, this.width, this.height);
    for (const [marks, from, to, changed] of [[before, 0, middle, false], [after, middle, this.width, true]] as const) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(from, 0, to - from, this.height);
      ctx.clip();
      ctx.save();
      ctx.translate(this.width / 2, this.height / 2);
      ctx.scale(this.scale, this.scale);
      ctx.translate(-this.centre[0], -this.centre[1]);
      for (const s of this.shapes) {
        ctx.fillStyle = changed ? tint(rows.get(s.name)) : LAND;
        ctx.fill(s.path);
      }
      for (const s of this.shapes) {
        ctx.lineWidth = (s.name === chosen ? 2.5 : 1) / this.scale;
        ctx.strokeStyle = s.name === chosen ? PEOPLE : BORDER;
        ctx.stroke(s.path);
      }
      ctx.restore();
      const size = this.width < 600 ? 1.5 : 2;
      for (const mood of [0, -1, 1]) {
        ctx.fillStyle = mood > 0 ? LATE : mood < 0 ? EARLY : PEOPLE;
        ctx.globalAlpha = mood ? 1 : 0.75;
        for (const m of marks) {
          if (m.mood !== mood) continue;
          const [x, y] = this.toScreen(this.flat([m.lon, m.lat]));
          ctx.beginPath();
          ctx.arc(x, y, mood ? size * 1.3 : size, 0, 7);
          ctx.fill();
        }
      }
      ctx.restore();
    }
    this.labels();
    ctx.fillStyle = PEOPLE;
    ctx.fillRect(middle - 1, 0, 2, this.height);
    ctx.beginPath();
    ctx.arc(middle, this.height * 0.55, 18, 0, 7);
    ctx.fill();
    ctx.fillStyle = GROUND;
    for (const way of [-1, 1]) {
      ctx.beginPath();
      ctx.moveTo(middle + way * 11, this.height * 0.55);
      ctx.lineTo(middle + way * 4, this.height * 0.55 - 6);
      ctx.lineTo(middle + way * 4, this.height * 0.55 + 6);
      ctx.fill();
    }
  }

  private labels(): void {
    const { ctx } = this;
    ctx.font = '13px "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif';
    [ctx.textBaseline, ctx.textAlign] = ["middle", "center"];
    const taken: Spot[] = [];
    for (const s of [...this.shapes].sort((a, b) => b.name.localeCompare(a.name, "zh-Hant"))) {
      const [x, y] = this.toScreen(s.at);
      if (x < 24 || x > this.width - 24 || taken.some((t) => Math.abs(t[0] - x) < 46 && Math.abs(t[1] - y) < 18)) continue;
      taken.push([x, y]);
      const name = s.name.slice(3, -1);
      ctx.strokeStyle = GROUND;
      ctx.lineWidth = 3;
      ctx.strokeText(name, x, y);
      ctx.fillStyle = LABEL;
      ctx.fillText(name, x, y);
    }
    ctx.textAlign = "start";
  }
}
