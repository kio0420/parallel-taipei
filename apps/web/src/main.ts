import { districts, reply, span, type Commutes } from "./commute.ts";
import { linesAt, minuteIndex, open, trainAt, trainsAt, whereabouts, type Day, type DayFile, type Story } from "./day.ts";
import { CityMap, COLOURS, type Spot } from "./map.ts";
import { aboutOther, aboutTarget, clock, heading, minutes, number, station, tally, tell, type Other, type Target } from "./words.ts";

const $ = <T extends Element = HTMLElement>(id: string) => document.getElementById(id) as unknown as T;

async function load<T>(name: string): Promise<T> {
  const answer = await fetch(`./data/${name}.json`);
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
  return answer.json();
}

function mood(t: number, trains: number): string {
  const h = t / 3600;
  if (!trains) return h < 12 ? "第一班車 06:00 從端點發車" : "今天的列車都收班了";
  if (h < 7) return "城市醒來";
  if (h < 9.5) return "早上尖峰";
  if (h < 16.5) return "白天";
  if (h < 19.5) return "下班尖峰";
  return h < 24 ? "晚上" : "末班車";
}

/** The aims that were missed are shown even if the day itself cannot be loaded. */
function confess(found: { targets: Target[]; others: Other[] }): void {
  const list = (id: string, entries: [string, string][]) =>
    $(id).replaceChildren(
      ...entries.map(([title, text]) => {
        const li = document.createElement("li");
        li.append(Object.assign(document.createElement("b"), { textContent: title }), document.createElement("br"), text);
        return li;
      }),
    );
  $("misses-title").textContent = tally(found.targets);
  list("targets", found.targets.map(aboutTarget));
  list("others", found.others.map(aboutOther));
}

function start(day: Day, rings: Spot[][], checked: { weighted_error: number; stations: number }): void {
  const canvas = $<HTMLCanvasElement>("map");
  const map = new CityMap(canvas, day, rings);
  const scrub = $<HTMLInputElement>("scrub");
  const speed = $<HTMLSelectElement>("speed");
  const tip = $("tip");
  let now = 5 * 3600 + 55 * 60;
  let playing = false;
  let story: Story | null = null;
  let told: { time: number; text: string }[] = [];
  let picked: { station: number } | { train: number } | null = null;
  let dirty = true;

  scrub.min = String(day.first);
  scrub.max = String(day.last);
  $("checked").textContent = `${checked.stations} 站每小時的出站人數，和另外兩週的實際紀錄平均相差 ${(checked.weighted_error * 100).toFixed(1)}%（目標 15%）。出站人次本身就是輸入，所以這只表示時間對得上，不代表能預測需求。`;

  const rows = day.lines.map((line) => {
    const row = document.createElement("tr");
    const key = document.createElement("i");
    key.style.color = COLOURS[line.id];
    if (line.id === "Y") key.className = "dashed";
    const cells = [0, 1, 2, 3].map(() => row.appendChild(document.createElement("td")));
    cells[0].append(key, line.name);
    $("lines").append(row);
    return cells;
  });

  function curve(): void {
    const svg = $<SVGSVGElement>("curve");
    const [w, h] = [svg.clientWidth, svg.clientHeight];
    const top = Math.max(...day.inside);
    const x = (i: number) => (i / (day.inside.length - 1)) * w;
    const y = (n: number) => h - 16 - (n / top) * (h - 20);
    const make = (name: string, set: Record<string, string | number>, text = "") => {
      const e = document.createElementNS("http://www.w3.org/2000/svg", name);
      for (const [k, v] of Object.entries(set)) e.setAttribute(k, String(v));
      e.textContent = text;
      return e;
    };
    const line = day.inside.map((n, i) => `${x(i).toFixed(1)},${y(n).toFixed(1)}`).join("L");
    const hours = [6, 9, 12, 15, 18, 21, 24].map((t) => make("text", { x: x(t * 60 - day.first_minute), y: h - 2, "text-anchor": "middle", fill: "#a9b2ad", "font-size": 13 }, clock(t * 3600)));
    svg.replaceChildren(
      make("path", { d: `M0,${y(0)}L${line}L${w},${y(0)}Z`, fill: "#fff6e5", opacity: 0.12 }),
      make("path", { d: `M${line}`, fill: "none", stroke: "#fff6e5", "stroke-width": 2, "stroke-linejoin": "round" }),
      ...hours,
      make("line", { id: "hand", y1: 0, y2: h - 16, stroke: "#fff6e5", "stroke-width": 2 }),
      make("circle", { id: "dot", r: 5, fill: "#fff6e5", stroke: "#141918", "stroke-width": 2 }),
    );
    const place = () => {
      const i = minuteIndex(day, now);
      const at = String(x((now - day.first) / 60));
      $<SVGElement>("hand").setAttribute("x1", at);
      $<SVGElement>("hand").setAttribute("x2", at);
      $<SVGElement>("dot").setAttribute("cx", at);
      $<SVGElement>("dot").setAttribute("cy", String(y(day.inside[i])));
    };
    moveHand = place;
  }
  let moveHand = () => {};

  function describe(what: { station: number } | { train: number }): string[] {
    if ("station" in what) {
      const wait = day.waiting[what.station];
      const most = wait.indexOf(Math.max(...wait));
      return [station(day, what.station), `月台上 ${number(wait[minuteIndex(day, now)])} 人候車`, `最多時 ${number(wait[most])} 人（${clock(day.first + most * 60)}）`];
    }
    const t = trainAt(day, what.train, now);
    if (!t) return [heading(day, what.train), "已到終點"];
    const next = `${t.part ? "下一站" : "停靠"}${station(day, t.route.stops[t.part ? t.leg + 1 : t.leg])}`;
    return [heading(day, what.train), `車上 ${number(t.riders)} 人，滿載 ${number(t.route.capacity)} 人`, next];
  }

  function render(): void {
    const trains = trainsAt(day, now);
    const i = minuteIndex(day, now);
    const where = story && whereabouts(story, now);
    map.draw({ trains, waiting: (s) => day.waiting[s][i], marked: where ?? picked });
    $("clock").textContent = clock(now);
    $("mood").textContent = mood(now, trains.length);
    $("aboard").textContent = number(day.aboard[i]);
    $("waiting").textContent = number(day.waiting.reduce((sum, w) => sum + w[i], 0));
    $("peak").textContent = `${number(day.inside[i])} 人`;
    linesAt(day, trains).forEach((l, k) => {
      rows[k][1].textContent = String(l.trains);
      rows[k][2].textContent = number(l.riders);
      rows[k][3].textContent = l.trains ? `${Math.round(l.fullest * 100)}%` : "–";
    });
    scrub.value = String(now);
    scrub.setAttribute("aria-valuetext", clock(now));
    moveHand();
    if (story) {
      const at = told.findLastIndex((s) => s.time <= now);
      [...$("steps").children].forEach((li, k) => (li.className = k === at ? "current" : k < at ? "past" : ""));
    }
    if (picked) {
      const [title, ...rest] = describe(picked);
      const b = document.createElement("b");
      b.textContent = title;
      tip.replaceChildren(b, ...rest.flatMap((r, k) => (k ? [document.createElement("br"), r] : [r])));
    }
    tip.hidden = !picked;
  }

  function play(on: boolean): void {
    playing = on;
    $("play").textContent = on ? "暫停" : "播放";
    $("play").setAttribute("aria-label", on ? "暫停" : "播放");
  }
  function jump(t: number): void {
    now = Math.min(day.last, Math.max(day.first, t));
    dirty = true;
  }

  wake = () => play(true);
  $("play").onclick = () => {
    if (now >= day.last) jump(5 * 3600 + 55 * 60);
    play(!playing);
  };
  scrub.oninput = () => jump(Number(scrub.value));

  $("pick").onclick = () => {
    // Somebody who sets out later today, if there is one.
    const later = day.passengers.filter((p) => p.steps[0][0] > now);
    const from = later.length ? later : day.passengers;
    story = from[Math.floor(Math.random() * from.length)];
    told = tell(day, story);
    const end = story.steps[story.steps.length - 1];
    $("who").textContent = `旅客 #${day.passengers.indexOf(story) + 1}：${station(day, story.from)}到${station(day, story.to)}，${end[1] === "exit" ? minutes(end[0] - story.steps[0][0]) : "沒有到達"}`;
    $("steps").replaceChildren(
      ...told.map((s) => {
        const li = document.createElement("li");
        li.append(clock(s.time), Object.assign(document.createElement("span"), { textContent: s.text }));
        return li;
      }),
    );
    $("story").hidden = false;
    $("hint").hidden = true;
    $("pick").textContent = "換一位旅客";
    picked = null;
    speed.value = "60";
    jump(story.steps[0][0] - 30);
    play(true);
  };
  $("drop").onclick = () => {
    story = null;
    $("story").hidden = true;
    $("hint").hidden = false;
    $("pick").textContent = "跟著一位旅客";
    dirty = true;
  };

  const point = (e: PointerEvent | WheelEvent): Spot => {
    const box = canvas.getBoundingClientRect();
    return [e.clientX - box.left, e.clientY - box.top];
  };
  const show = (e: PointerEvent) => {
    const [x, y] = point(e);
    picked = map.hit(x, y, trainsAt(day, now));
    tip.style.left = `${Math.max(8, Math.min(x + 14, canvas.clientWidth - 220))}px`;
    tip.style.top = `${Math.max(8, Math.min(y + 14, canvas.clientHeight - 90))}px`;
    dirty = true;
  };
  const fingers = new Map<number, Spot>();
  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId);
    fingers.set(e.pointerId, point(e));
    show(e);
  };
  canvas.onpointermove = (e) => {
    const before = fingers.get(e.pointerId);
    if (!before) return show(e);
    const at = point(e);
    const other = [...fingers].find(([id]) => id !== e.pointerId)?.[1];
    if (other) map.zoom(Math.hypot(at[0] - other[0], at[1] - other[1]) / (Math.hypot(before[0] - other[0], before[1] - other[1]) || 1), ...other);
    else map.pan(at[0] - before[0], at[1] - before[1]);
    fingers.set(e.pointerId, at);
    dirty = true;
  };
  canvas.onpointerup = canvas.onpointercancel = (e) => void fingers.delete(e.pointerId);
  canvas.onpointerleave = () => {
    picked = null;
    dirty = true;
  };
  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      map.zoom(Math.exp(-e.deltaY * 0.0015), ...point(e));
      dirty = true;
    },
    { passive: false },
  );
  const fit = () => {
    map.resize(canvas.clientWidth < 600 ? 90 : 0);
    dirty = true;
  };
  $("zoom-in").onclick = () => (map.zoom(1.5), (dirty = true));
  $("zoom-out").onclick = () => (map.zoom(1 / 1.5), (dirty = true));
  $("zoom-all").onclick = fit;
  document.addEventListener("keydown", (e) => {
    if (e.key === " " && !(e.target instanceof HTMLButtonElement || e.target instanceof HTMLSelectElement || (e.target as Element).closest?.("summary"))) {
      e.preventDefault();
      $("play").click();
    }
  });
  new ResizeObserver(fit).observe(canvas);
  new ResizeObserver(() => (curve(), (dirty = true))).observe($("curve"));

  let last = 0;
  requestAnimationFrame(function tick(ms) {
    // After a pause in drawing (another tab) carry on from where it was.
    const passed = Math.min(0.1, (ms - last) / 1000);
    last = ms;
    if (playing) {
      jump(now + passed * Number(speed.value));
      if (now >= day.last) play(false);
    }
    if (dirty) {
      dirty = false;
      render();
    }
    requestAnimationFrame(tick);
  });
}

/** The question before the city wakes up. Works on its own, whatever happens to the day. */
let wake = () => {};
function opening(c: Commutes): void {
  const [home, work, leave] = ["home", "work", "leave"].map((id) => $<HTMLSelectElement>(id));
  for (const s of [home, work]) s.append(new Option("請選擇", ""), ...districts(c).map((d) => new Option(d, d)));
  leave.append(...c.about.slots.map((t, i) => new Option(span(t), String(i), t === 7.5 * 3600, t === 7.5 * 3600)));
  for (const s of [home, work, leave]) {
    s.onchange = () => {
      $("answer").hidden = !home.value || !work.value;
      if (!home.value || !work.value) return;
      const { headline, rest } = reply(c, home.value, work.value, Number(leave.value));
      $("takes").textContent = headline;
      $("because").replaceChildren(...rest.map((t) => Object.assign(document.createElement("li"), { textContent: t })));
    };
  }
  const box = $<HTMLDialogElement>("opening");
  $("ask").onclick = () => box.showModal();
  $("wake").onclick = () => {
    box.close();
    wake();
  };
  // A link to a part of the page goes there, not to the question.
  if (!location.hash) box.showModal();
}

load<Commutes>("commute")
  .then(opening)
  .catch(() => ($("ask").parentElement!.hidden = true));
load<{ targets: Target[]; others: Other[] }>("targets")
  .then(confess)
  .catch((e) => ($("targets").textContent = `清單載入失敗：${e.message}`));
Promise.all([load<DayFile>("day"), load<{ rings: Spot[][] }>("basemap"), load<{ weighted_error: number; stations: number }>("validation")])
  .then(([file, base, checked]) => start(open(file), base.rings, checked))
  .catch((e) => ($("mood").textContent = `資料載入失敗：${e.message}`));
