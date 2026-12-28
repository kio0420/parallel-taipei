// Makes public/film.mp4 and film.jpg out of the pages themselves. Needs Playwright with Chromium, and ffmpeg.
//
//     npm run data && npx vite --port 5199 &
//     node film.cjs http://localhost:5199
//
// Every frame is set, not recorded: the clock of the page is moved by hand, so a slow computer makes the same film.
const { chromium } = require("playwright");
const { execFileSync } = require("node:child_process");
const { mkdtempSync, rmSync } = require("node:fs");
const { join } = require("node:path");

const site = process.argv[2] ?? "http://localhost:5199";
const FPS = 24;
const [WIDE, HIGH, WORDS] = [1280, 720, 84];
const work = mkdtempSync(join(require("node:os").tmpdir(), "film-"));

const stage = `<!doctype html><meta charset="utf-8"><style>
body { margin: 0; background: #0c0f0e; color: #f1efe8; font: 26px/1.35 "Noto Sans TC", "Noto Sans CJK TC", "PingFang TC", "Microsoft JhengHei", sans-serif; overflow: hidden; }
iframe { display: block; width: ${WIDE}px; height: ${HIGH - WORDS}px; border: 0; }
p { display: grid; place-content: center; height: ${WORDS}px; margin: 0; text-align: center; }
#card { position: absolute; inset: 0; display: grid; place-content: center; gap: 12px; background: #0c0f0e; text-align: center; font-size: 24px; color: #a9b2ad; }
#card b { font-size: 64px; font-weight: 500; color: #f1efe8; }
#card[hidden] { display: none; }
</style><iframe></iframe><p></p><div id="card" hidden></div>`;

/** Films one page. `act` gets the page inside, `say` for the words below and `roll` to take frames. */
async function scene(browser, name, path, act) {
  const page = await browser.newPage({ viewport: { width: WIDE, height: HIGH } });
  page.on("pageerror", (e) => { throw e; });
  await page.route("**/stage.html", (r) => r.fulfill({ contentType: "text/html", body: stage }));
  await page.goto(`${site}/stage.html`);
  await page.evaluate((src) => new Promise((done) => {
    const f = document.querySelector("iframe");
    f.onload = done;
    f.src = src;
  }), path);
  const inside = page.frames().find((f) => f !== page.mainFrame());
  await page.evaluate(() => document.fonts.ready);
  let n = 0;
  const say = (words) => page.evaluate((w) => (document.querySelector("p").textContent = w), words);
  /** `each(part)` runs before every frame, with part going from 0 to 1. */
  const roll = async (seconds, each) => {
    const all = Math.round(seconds * FPS);
    for (let i = 0; i < all; i++) {
      if (each) {
        await each(i / (all - 1));
        await inside.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      }
      await page.screenshot({ path: join(work, `${name}-${String(n++).padStart(5, "0")}.jpg`), type: "jpeg", quality: 95 });
    }
  };
  await act({ page, inside, say, roll });
  await page.close();
  const film = join(work, `${name}.mp4`);
  execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-framerate", String(FPS), "-i", join(work, `${name}-%05d.jpg`), "-c:v", "libx264", "-preset", "slow", "-crf", "24", "-pix_fmt", "yuv420p", "-threads", "1", film]);
  return film;
}

const clock = (inside, t) => inside.evaluate((now) => {
  const s = document.getElementById("scrub");
  s.step = "1";
  s.value = String(now);
  s.dispatchEvent(new Event("input"));
}, t);
const at = (h, m = 0) => h * 3600 + m * 60;
const between = (a, b) => (part) => a + (b - a) * part;
const smooth = (p) => p * p * (3 - 2 * p);

const scenes = [
  ["1-question", "/index.html", async ({ inside, say, roll }) => {
    await inside.waitForFunction(() => document.getElementById("opening").open && document.querySelectorAll("#lines tr").length > 0);
    await say("平行台北：一群虛擬市民的平日");
    await roll(3.5);
    await inside.selectOption("#home", "新北市板橋區");
    await roll(0.8);
    await inside.selectOption("#work", "臺北市信義區");
    await say("答案來自同一時間、走同一段路的模擬旅客");
    await roll(5);
    await inside.evaluate(() => document.getElementById("opening").close());
    await say("捷運的一天：線上的點是列車，白心愈大，車上人愈多");
    const day = between(at(5, 55), at(9, 10));
    await roll(9, (p) => clock(inside, day(p)));
    // The same rider in every film.
    await inside.evaluate(() => { Math.random = () => 0.4242; });
    await inside.click("#pick");
    await inside.click("#play");
    await inside.evaluate(() => document.getElementById("story").scrollIntoView());
    await say("跟著一位旅客：每一步都來自模擬，不是真人");
    const from = Number(await inside.inputValue("#scrub"));
    await roll(7, (p) => clock(inside, from + 45 * 60 * p));
  }],
  ["2-twins", "/compare.html", async ({ inside, say, roll }) => {
    const pick = async (id) => {
      await inside.selectOption("#scenario", id);
      await inside.waitForFunction(() => document.getElementById("mood").textContent === "");
    };
    const divide = (part) => inside.evaluate((v) => {
      const d = document.getElementById("divider");
      d.value = String(v);
      d.dispatchEvent(new Event("input"));
    }, part * 100);
    await inside.waitForFunction(() => document.querySelectorAll("#scenario option").length > 0);
    await pick("bl_peak_closure");
    await say("兩個台北：左邊照常，右邊板南線早上停駛。愈橘的地區慢愈多");
    const morning = between(at(7), at(10));
    await roll(9, async (p) => {
      await divide(0.5 + 0.35 * Math.sin(p * Math.PI * 2));
      await clock(inside, morning(p));
    });
    await pick("zhongxiao_bridge_closed");
    await say("封閉忠孝橋一天：三重、新莊一帶最不利");
    await roll(7, async (p) => {
      await divide(0.5 - 0.3 * smooth(p));
      await clock(inside, morning(p));
    });
  }],
  ["3-bus", "/design.html", async ({ inside, say, roll }) => {
    await inside.waitForFunction(() => document.getElementById("mood").textContent === "", null, { timeout: 60_000 });
    await say("設計公車：在地圖上點出站牌");
    await roll(1.5);
    await inside.click("#example");
    await inside.waitForFunction(() => /\d/.test(document.getElementById("headline").textContent) && !document.querySelector("aside.waiting"), null, { timeout: 60_000 });
    await say("立刻得到快速估計，並附上可能的範圍");
    await roll(4.5);
    await inside.selectOption("#headway", "20");
    await inside.waitForTimeout(200);
    await inside.waitForFunction(() => !document.querySelector("aside.waiting"), null, { timeout: 60_000 });
    await say("改成 20 分鐘一班，搭的人就變少");
    await roll(4);
  }],
  ["4-honest", "/method.html", async ({ page, inside, say, roll }) => {
    await inside.waitForFunction(() => document.querySelectorAll("#targets tr").length > 0);
    const [from, to] = await inside.evaluate(() => {
      const y = (id) => document.getElementById(id).getBoundingClientRect().top + scrollY;
      return [y("checked") - 24, y("others") - 420];
    });
    await say("大多數檢驗目標沒有達到，網頁全部列出來。結果只能看方向");
    await roll(1.5, () => inside.evaluate((y) => scrollTo(0, y), from));
    await roll(6, (p) => inside.evaluate((y) => scrollTo(0, y), from + (to - from) * smooth(p)));
    await page.evaluate(() => {
      const card = document.getElementById("card");
      card.innerHTML = "<b>平行台北</b><span>所有市民都是合成的，不使用 AI</span><span>道路與區界 © OpenStreetMap contributors（ODbL）</span><span>政府開放資料：臺北捷運公司、臺北市、新北市、內政部</span>";
      card.hidden = false;
    });
    await roll(4);
  }],
];

(async () => {
  const browser = await chromium.launch();
  try {
    const films = await Promise.all(scenes.map((s) => scene(browser, ...s)));
    const list = join(work, "list.txt");
    require("node:fs").writeFileSync(list, films.map((f) => `file '${f}'\n`).join(""));
    const out = (name) => join(__dirname, "public", name);
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", list, "-c", "copy", "-movflags", "+faststart", out("film.mp4")]);
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-ss", "14", "-i", out("film.mp4"), "-frames:v", "1", "-q:v", "4", out("film.jpg")]);
  } finally {
    await browser.close();
    rmSync(work, { recursive: true });
  }
})();
