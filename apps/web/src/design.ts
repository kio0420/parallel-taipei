import { Ground } from "./ground.ts";
import { add, between, facts, headline, HEADWAYS, MOST_STOPS, move, origins, PERIODS, read, remove, ROOM, rough, scenario, spread, toMetres, warnings, type Degrees, type Metres, type Range, type Stops, type Told } from "./line.ts";

const $ = <T extends Element = HTMLElement>(id: string) => document.getElementById(id) as unknown as T;

type About = { routes: string[]; stations: string[]; at: Degrees[]; lines: { line: string; stations: number[] }[]; range: Range; example: object };
type Districts = Record<string, { at: Degrees; rings: Degrees[][] }>;
type Heard = { ready?: true; zones?: number; roads?: Int32Array; failed?: string; id?: number; done?: boolean; told?: Told; wrong?: string };

async function load<T>(name: string): Promise<T> {
  const answer = await fetch(`./data/${name}`);
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
  return answer.json();
}

function row(cells: string[], strong = false): HTMLTableRowElement {
  const tr = document.createElement("tr");
  for (const [i, text] of cells.entries()) {
    const td = document.createElement("td");
    td.append(strong && i ? Object.assign(document.createElement("b"), { textContent: text }) : text);
    tr.append(td);
  }
  return tr;
}

function start(about: About, districts: Districts): void {
  const canvas = $<HTMLCanvasElement>("map");
  const ground = new Ground(
    canvas,
    Object.entries(districts).map(([name, d]) => ({ name, at: toMetres(d.at), rings: d.rings.map((r) => r.map(toMetres)) })),
    about.stations.map((name, i) => ({ name, at: toMetres(about.at[i]) })),
    about.lines,
  );
  const headway = $<HTMLSelectElement>("headway");
  headway.append(...HEADWAYS.map((m) => new Option(`${m} 分鐘一班`, String(m), m === 10, m === 10)));
  let stops: Stops = [];
  let before: Stops[] = [];
  let chosen = -1;
  let told: Told | null = null;
  let ready = false;
  let asked = 0;
  let aim = false;
  let dirty = true;
  let name = "我的公車";

  const worker = new Worker(new URL("./design.worker.ts", import.meta.url), { type: "module" });
  const fail = (why: string) => ($("mood").textContent = `快速模型載入失敗：${why}`);
  worker.onerror = (e) => fail(e.message || "瀏覽器不支援");
  worker.onmessage = ({ data }: MessageEvent<Heard>) => {
    if (data.failed) return void fail(data.failed);
    if (data.ready) {
      ready = true;
      ground.setStreets(data.roads!);
      $("zones").textContent = String(data.zones);
      $("mood").textContent = "";
      dirty = true;
      return ask();
    }
    if (data.id !== asked) return;
    told = data.told ?? null;
    tell(data.wrong);
    $("export").toggleAttribute("disabled", !data.done || !told);
    document.querySelector("aside")!.classList.toggle("waiting", !data.done);
    dirty = true;
  };
  worker.postMessage(new URL("./data/lite/", location.href).href);

  function tell(wrong?: string): void {
    const known = { "no road between two stops": "有兩站之間沒有公車能走的路，請移動站牌。", "two stops in the same place": "有兩站放在同一個位置。" } as Record<string, string>;
    $("headline").textContent = wrong ? (known[wrong] ?? wrong) : told ? headline(told) : stops.length ? "再點一站，就有路線" : "在地圖上點出第一站";
    $("spread").textContent = told ? spread(told, about.range) : "";
    $("warnings").replaceChildren(...(told?.riders === undefined ? [] : warnings(told)).map((w) => Object.assign(document.createElement("li"), { textContent: w })));
    $("results").hidden = !told;
    if (!told) return;
    $("facts").replaceChildren(...facts(told).map((f) => row(f, true)));
    // While the riders are counted, the old numbers stay, faded.
    if (told.riders === undefined) return;
    const t = told;
    const from = origins(t);
    $("origins").replaceChildren(...(from.length ? from.map((f) => row(f, true)) : [row(["乘客太少，看不出來"])]));
    $("periods").replaceChildren(...PERIODS.map((p, i) => row([p, rough(t.by_period![i]), `${Math.round(t.fullest![i])} 人${t.fullest![i] > ROOM ? "，坐不下" : ""}`])));
    $("stops").replaceChildren(
      ...t.boarding!.map((n, i) => {
        const li = document.createElement("li");
        li.append(`第 ${i + 1} 站`, Object.assign(document.createElement("span"), { textContent: rough(n) }));
        return li;
      }),
    );
    $("routes").replaceChildren(...(t.routes.length ? t.routes.map(([r, percent]) => row([about.routes[r], `${percent}%`])) : [row(["沒有公車走同樣的站"])]));
  }

  function ask(): void {
    asked++;
    $("undo").toggleAttribute("disabled", !before.length);
    $("clear").toggleAttribute("disabled", !stops.length);
    $("remove").toggleAttribute("disabled", chosen < 0);
    $("export").toggleAttribute("disabled", true);
    dirty = true;
    if (stops.length < 2 || !ready) {
      told = null;
      return tell();
    }
    document.querySelector("aside")!.classList.add("waiting");
    worker.postMessage({ id: asked, stops, headway_s: Number(headway.value) * 60 });
  }

  function change(next: Stops, choose = -1): void {
    if (next === stops) return;
    before = [...before.slice(-99), stops];
    [stops, chosen] = [next, choose];
    ask();
  }

  function put(at: Metres, onLine: boolean): void {
    if (stops.length >= MOST_STOPS) return void ($("mood").textContent = `最多 ${MOST_STOPS} 站`);
    const next = onLine ? between(stops, at) : add(stops, at);
    change(next, next.indexOf(at));
  }

  function open(text: string): void {
    try {
      const found = read(text);
      name = found.name;
      headway.value = String(found.headway);
      change(found.stops);
      ground.fit(stops);
      $("mood").textContent = "";
    } catch (e) {
      $("mood").textContent = `打不開檔案：${(e as Error).message}`;
    }
  }

  const undo = () => {
    const last = before.pop();
    if (!last) return;
    [stops, chosen] = [last, -1];
    ask();
  };
  const drop = () => chosen >= 0 && change(remove(stops, chosen));
  $("undo").onclick = undo;
  $("remove").onclick = drop;
  $("clear").onclick = () => change([]);
  $("example").onclick = () => open(JSON.stringify(about.example));
  headway.onchange = ask;
  $("closer").onclick = () => (ground.zoom(1.5), (dirty = true));
  $("farther").onclick = () => (ground.zoom(1 / 1.5), (dirty = true));
  $("export").onclick = () => {
    if (!told) return;
    const text = JSON.stringify(scenario(name, stops, Number(headway.value), told), null, 1);
    const link = Object.assign(document.createElement("a"), { href: URL.createObjectURL(new Blob([text], { type: "application/json" })), download: "my_bus.json" });
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
  };
  $<HTMLInputElement>("import").onchange = async (e) => {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (file) open(await file.text());
  };

  // One finger or the mouse: tap to put a stop, drag a stop to move it, drag the ground to move the map. Two: zoom.
  const down = new Map<number, Metres>();
  let held = -1;
  let was: Stops = stops;
  let moved = false;
  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId);
    down.set(e.pointerId, [e.offsetX, e.offsetY]);
    aim = false;
    if (down.size > 1) {
      if (held >= 0) stops = was;
      held = -1;
      moved = true;
      return;
    }
    moved = false;
    was = stops;
    held = ground.stopAt(e.offsetX, e.offsetY, stops);
  };
  canvas.onpointermove = (e) => {
    const from = down.get(e.pointerId);
    if (!from) {
      canvas.classList.toggle("stop", ground.stopAt(e.offsetX, e.offsetY, stops) >= 0);
      return;
    }
    const to: Metres = [e.offsetX, e.offsetY];
    if (down.size === 2) {
      const other = [...down].find(([id]) => id !== e.pointerId)![1];
      const [a, b] = [from, to].map((p) => Math.hypot(p[0] - other[0], p[1] - other[1]) || 1);
      ground.zoom(b / a, (to[0] + other[0]) / 2, (to[1] + other[1]) / 2);
      ground.pan((to[0] - from[0]) / 2, (to[1] - from[1]) / 2);
    } else {
      if (!moved && Math.hypot(to[0] - from[0], to[1] - from[1]) < 5) return;
      moved = true;
      if (held >= 0) stops = move(stops, held, ground.toMetres(...to));
      else ground.pan(to[0] - from[0], to[1] - from[1]);
    }
    down.set(e.pointerId, to);
    dirty = true;
  };
  const up = (e: PointerEvent, cancelled: boolean) => {
    if (!down.delete(e.pointerId) || down.size) return;
    const at: Metres = [e.offsetX, e.offsetY];
    if (held >= 0 && moved) {
      const next = stops;
      stops = was;
      if (!cancelled) change(next, held);
    } else if (held >= 0) {
      chosen = chosen === held ? -1 : held;
      $("remove").toggleAttribute("disabled", chosen < 0);
    } else if (!moved && !cancelled) {
      put(ground.toMetres(...at), !!told && ground.onLine(...at, told.road[0]));
    }
    held = -1;
    dirty = true;
  };
  canvas.onpointerup = (e) => up(e, false);
  canvas.onpointercancel = (e) => up(e, true);
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    ground.zoom(Math.exp(-e.deltaY / 400), e.offsetX, e.offsetY);
    dirty = true;
  }, { passive: false });
  canvas.onkeydown = (e) => {
    const step: Record<string, Metres> = { ArrowLeft: [40, 0], ArrowRight: [-40, 0], ArrowUp: [0, 40], ArrowDown: [0, -40] };
    if (step[e.key]) ground.pan(...step[e.key]);
    else if (e.key === "Enter") put(ground.middle(), false);
    else if (e.key === "+" || e.key === "=") ground.zoom(1.3);
    else if (e.key === "-") ground.zoom(1 / 1.3);
    else if (e.key === "Delete" || e.key === "Backspace") drop();
    else if (e.key === "z" && (e.ctrlKey || e.metaKey)) undo();
    else return;
    e.preventDefault();
    aim = true;
    dirty = true;
  };
  canvas.onblur = () => ((aim = false), (dirty = true));

  const r = about.range;
  $("compared").textContent = `和精細版比較 ${r.lines} 條隨機路線：精細版是快速估計的 ${r.low} 到 ${r.high} 倍，上面的範圍由此而來。這不是和真實公車比較。`;
  new ResizeObserver(() => (ground.resize(), (dirty = true))).observe(canvas);
  ground.resize();
  const frame = () => {
    if (dirty) {
      dirty = false;
      // While a stop is dragged the old road would be wrong.
      const road = held >= 0 && moved ? stops : (told?.road[0] ?? stops);
      ground.draw(stops, road, held >= 0 && moved ? [] : (told?.road[1] ?? []), chosen, aim);
    }
    requestAnimationFrame(frame);
  };
  frame();
}

Promise.all([load<About>("lite/about.json"), load<{ districts: Districts }>("lite/districts.json")])
  .then(([about, districts]) => start(about, districts.districts))
  .catch((e) => ($("mood").textContent = `資料載入失敗：${e.message}`));
