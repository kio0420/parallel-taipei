import { about, curveLabel, DAWN, DUSK, facts, headline, kindName, more, recovered, responseName, spread, STEPS, underWay, type About, type Answer, type Response, type Row, type Scenario, type Shown } from "./cities.ts";
import { BETTER, EARLY, LATE, PEOPLE, Twins, WORSE, type Districts } from "./twins.ts";
import { clock } from "./words.ts";

const $ = <T extends Element = HTMLElement>(id: string) => document.getElementById(id) as unknown as T;

async function load<T>(name: string): Promise<T> {
  const answer = await fetch(`./data/cities/${name}.json`);
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
  return answer.json();
}

function make<K extends keyof HTMLElementTagNameMap>(name: K, text = "", kind = ""): HTMLElementTagNameMap[K] {
  const e = document.createElement(name);
  e.textContent = text;
  if (kind) e.className = kind;
  return e;
}

function start(file: { about: About; scenarios: Scenario[] }, districts: Districts): void {
  const canvas = $<HTMLCanvasElement>("map");
  const twins = new Twins(canvas, districts);
  const scrub = $<HTMLInputElement>("scrub");
  const divider = $<HTMLInputElement>("divider");
  const speed = $<HTMLSelectElement>("speed");
  const tip = $("tip");
  let now = 7 * 3600 + 30 * 60;
  let playing = false;
  let wide = false;
  let scenario = file.scenarios[0];
  let response: Response = "first_day";
  let shown: Shown = {};
  let rows = new Map<string, Row>();
  let chosen: string | null = null;
  let dirty = true;
  let moveHand = () => {};
  const kept = new Map<string, Promise<Shown>>();

  scrub.min = String(DAWN);
  scrub.max = String(DUSK);

  const choice = $<HTMLSelectElement>("scenario");
  for (const group of new Set(file.scenarios.map((s) => s.group))) {
    const g = document.createElement("optgroup");
    g.label = group;
    file.scenarios.filter((s) => s.group === group).forEach((s) => g.append(new Option(s.name, s.id)));
    choice.append(g);
  }
  for (const [id, colours] of [["worse", WORSE], ["better", BETTER]] as const) {
    $(id).replaceChildren(...colours.map((c) => Object.assign(make("i"), { style: `background:${c}` })));
  }
  $("steps").textContent = `顏色深淺：每趟差 0.1、${STEPS.join("、")} 分鐘以上。每個情境用同一套顏色。`;
  for (const [id, c] of [["late", LATE], ["early", EARLY], ["same", PEOPLE]]) $(id).style.background = c;

  function groups(id: string, list: Row[], name: (r: Row) => string): void {
    $(id).replaceChildren(
      ...list.filter((r) => r.journeys > 0).map((r) => {
        const tr = make("tr");
        tr.append(make("td", name(r)), make("td", r.sure ? more(r.change) : "看不出"));
        return tr;
      }),
    );
  }

  function tell(a: Answer): void {
    $("trust").textContent = scenario.trust;
    $("trust").className = scenario.trust === "玩具情境" ? "toy" : "";
    $("trust-why").textContent = scenario.trust === "玩具情境" ? "改動太極端，只供探索，數字沒有意義。" : "可以看變好或變差，不能引用精確數字。";
    $("headline").textContent = headline(a);
    $("spread").textContent = spread(a);
    $("felt").textContent = `${a.longer_by_5_percent}% 的行程多花 5 分鐘以上，${a.shorter_by_5_percent}% 少花 5 分鐘以上。${recovered(a, response)}`;
    const list = (id: string, names: string[], none: string) => {
      const found = names.map((n) => {
        const li = make("li");
        li.append(make("span", n), make("b", more(rows.get(n)!.change)));
        return li;
      });
      $(id).replaceChildren(...(found.length ? found : [make("li", none, "none")]));
    };
    list("worst", a.worst, "沒有一區在每次重跑都變慢");
    list("best", a.best, "沒有一區在每次重跑都變快");
    $("facts").replaceChildren(
      ...facts(a).map((f) => {
        const tr = make("tr");
        tr.append(...f.map((v) => make("td", v)));
        return tr;
      }),
    );
    groups("ages", a.ages, (r) => (r.name === "?" ? "外縣市（年齡不明）" : `${r.name.replace("+", " 歲以上").replace(/(\d)$/, "$1 歲")}`));
    groups("kinds", a.kinds, (r) => `平常${kindName[r.name]}`);
    $("notes").replaceChildren(...scenario.notes.map((n) => make("li", n)));
  }

  async function show(): Promise<void> {
    const mine = scenario;
    if (!mine.responses[response]) response = Object.keys(mine.responses)[0] as Response;
    const a = mine.responses[response]!;
    rows = new Map(a.zones.map((z) => [z.name, z]));
    $("responses").replaceChildren(
      ...(Object.keys(mine.responses) as Response[]).map((r) => {
        const b = make("button", responseName[r]);
        b.setAttribute("aria-pressed", String(r === response));
        b.onclick = () => ((response = r), void show());
        return b;
      }),
    );
    tell(a);
    shown = {};
    dirty = true;
    if (!kept.has(mine.id)) kept.set(mine.id, load<Shown>(mine.id));
    try {
      const found = await kept.get(mine.id)!;
      if (scenario !== mine) return;
      shown = found;
      $("mood").textContent = "";
      curve();
    } catch (e) {
      kept.delete(mine.id);
      if (scenario === mine) $("mood").textContent = `地圖資料載入失敗：${(e as Error).message}`;
    }
    dirty = true;
  }

  function curve(): void {
    const both = shown[response]?.on_the_way;
    const svg = $<SVGSVGElement>("curve");
    const [w, h] = [svg.clientWidth, svg.clientHeight];
    if (!both || !w) return;
    const top = Math.max(...both[0], ...both[1]);
    const x = (i: number) => (i / (both[0].length - 1)) * w;
    const y = (n: number) => h - 16 - (n / top) * (h - 20);
    const draw = (name: string, set: Record<string, string | number>, text = "") => {
      const e = document.createElementNS("http://www.w3.org/2000/svg", name);
      for (const [k, v] of Object.entries(set)) e.setAttribute(k, String(v));
      e.textContent = text;
      return e;
    };
    const line = (v: number[]) => `M${v.map((n, i) => `${x(i).toFixed(1)},${y(n).toFixed(1)}`).join("L")}`;
    const at = (t: number) => ((t - DAWN) / (DUSK - DAWN)) * w;
    svg.replaceChildren(
      draw("path", { d: line(both[0]), fill: "none", stroke: PEOPLE, "stroke-width": 2, "stroke-linejoin": "round" }),
      draw("path", { d: line(both[1]), fill: "none", stroke: LATE, "stroke-width": 2, "stroke-linejoin": "round", "stroke-dasharray": "5 3" }),
      ...[6, 9, 12, 15, 18, 21, 24, 27].map((t) => draw("text", { x: at(t * 3600), y: h - 2, "text-anchor": "middle", fill: "#a9b2ad", "font-size": 13 }, clock(t * 3600))),
      draw("line", { id: "hand", y1: 0, y2: h - 16, stroke: PEOPLE, "stroke-width": 2 }),
    );
    moveHand = () => ["x1", "x2"].forEach((k) => $<SVGElement>("hand").setAttribute(k, String(at(now))));
  }

  function render(): void {
    const part = shown[response];
    const [before, after] = part ? [underWay(part.dots, 0, now), underWay(part.dots, 1, now)] : [[], []];
    twins.draw(before, after, rows, chosen);
    $("clock").textContent = clock(now);
    scrub.value = String(now);
    scrub.setAttribute("aria-valuetext", clock(now));
    if (part) {
      const i = Math.min(part.on_the_way[0].length - 1, Math.floor((now - DAWN) / 300));
      $("count").textContent = curveLabel(now, part.on_the_way[0][i], part.on_the_way[1][i]);
    }
    moveHand();
    const row = chosen ? rows.get(chosen) : undefined;
    tip.hidden = !row;
    if (row) tip.replaceChildren(make("b", row.name), about(row));
  }

  function play(on: boolean): void {
    playing = on;
    $("play").textContent = on ? "暫停" : "播放";
    $("play").setAttribute("aria-label", on ? "暫停" : "播放");
  }
  const jump = (t: number) => {
    now = Math.min(DUSK, Math.max(DAWN, t));
    dirty = true;
  };
  const divide = (part: number) => {
    twins.part = Math.min(1, Math.max(0, part));
    divider.value = String(Math.round(twins.part * 100));
    canvas.parentElement!.style.setProperty("--at", `${twins.part * 100}%`);
    dirty = true;
  };

  choice.onchange = () => {
    scenario = file.scenarios.find((s) => s.id === choice.value)!;
    void show();
  };
  $("play").onclick = () => {
    if (now >= DUSK) jump(DAWN);
    play(!playing);
  };
  scrub.oninput = () => jump(Number(scrub.value));
  divider.oninput = () => divide(Number(divider.value) / 100);
  const fit = () => {
    twins.resize(wide, canvas.clientWidth < 600 ? 96 : 40);
    dirty = true;
  };
  $("wide").onclick = () => {
    wide = !wide;
    $("wide").textContent = wide ? "只看市區" : "看整個雙北";
    fit();
  };

  let held = false;
  const where = (e: PointerEvent) => {
    const box = canvas.getBoundingClientRect();
    const [x, y] = [e.clientX - box.left, e.clientY - box.top];
    if (held) divide(x / canvas.clientWidth);
    chosen = twins.district(x, y);
    tip.style.left = `${Math.max(8, Math.min(x + 14, canvas.clientWidth - 220))}px`;
    tip.style.top = `${Math.max(8, Math.min(y + 14, canvas.clientHeight - 80))}px`;
    dirty = true;
  };
  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId);
    const x = e.clientX - canvas.getBoundingClientRect().left;
    held = Math.abs(x - twins.part * canvas.clientWidth) < 28;
    where(e);
  };
  canvas.onpointermove = where;
  canvas.onpointerup = canvas.onpointercancel = () => void (held = false);
  canvas.onpointerleave = () => {
    chosen = null;
    dirty = true;
  };
  document.addEventListener("keydown", (e) => {
    if (e.key === " " && !(e.target instanceof HTMLButtonElement || e.target instanceof HTMLSelectElement || (e.target as Element).closest?.("summary"))) {
      e.preventDefault();
      $("play").click();
    }
  });
  new ResizeObserver(fit).observe(canvas);
  new ResizeObserver(() => (curve(), (dirty = true))).observe($("curve"));

  const a = file.about;
  $("how").textContent = `數字是 ${a.seeds.length} 個種子的平均，每個種子抽 ${100 / a.each_stands_for}% 的市民。第一天的停駛、封橋與大雨，另外用 ${100 / a.finer_each_stands_for}% 抽樣確認。「適應後」是每天重複 ${a.days} 天，和多過同樣天數、但沒有改變的城市相比。`;
  void show();

  let last = 0;
  requestAnimationFrame(function tick(ms) {
    const passed = Math.min(0.1, (ms - last) / 1000);
    last = ms;
    if (playing) {
      jump(now + passed * Number(speed.value));
      if (now >= DUSK) play(false);
    }
    if (dirty) {
      dirty = false;
      render();
    }
    requestAnimationFrame(tick);
  });
}

Promise.all([load<{ about: About; scenarios: Scenario[] }>("index"), load<{ districts: Districts }>("districts")])
  .then(([file, d]) => start(file, d.districts))
  .catch((e) => ($("mood").textContent = `資料載入失敗：${e.message}`));
