# 平行台北

合成市民在臺北路網上過一天的模擬。規格見 [SPEC.md](SPEC.md)。

造出 74 萬位虛擬市民，讓他們在雙北的道路、捷運與公車路線上過一個平日，再改變一件事：板南線停駛、忠孝橋封閉、下大雨、多開一條公車。看誰受影響。

**只能看方向，不能引用精確數字。** 整個城市的模型大多沒有達到檢驗目標：捷運逐站逐時差 58%（目標 15%），離峰人次只有實際的三成五，車流量還沒有資料可檢驗。見[檢驗](docs/VALIDATION.md)。

| 頁面 | 內容 |
|---|---|
| `index.html` | 開場問題「如果板南線停駛，你要花多久才能到公司？」，以及捷運的一天 |
| `compare.html` | 兩個台北：10 個情境，誰受益、誰受害 |
| `design.html` | 設計公車：畫一條路線，立刻得到快速估計 |
| `method.html` | 方法、檢驗結果、資料來源與一分鐘影片 |

v1.0：規格的 T01 至 T20 都完成。[和規格不同或沒做到的事](docs/V1.md)。

- [資料盤點](docs/DATA_INVENTORY.md)
- [資料年月](docs/DATA_VINTAGE.md)
- [假設](docs/ASSUMPTIONS.md)
- [模型](docs/MODEL.md)
- [模擬器評估](docs/SIMULATOR_EVALUATION.md)
- [檢驗](docs/VALIDATION.md)
- [捷運資料包](data/city/metro/README.md)
- [公車資料包](data/city/bus/README.md)
- [道路資料包](data/city/roads/README.md)：© OpenStreetMap contributors，ODbL
- [人口資料包](data/city/population/README.md)
- [運具資料包](data/city/modes/README.md)
- [快速模型的城市](data/city/lite/README.md)：© OpenStreetMap contributors，ODbL
- [區界](data/city/basemap/README.md)：其中 `districts.json` © OpenStreetMap contributors，ODbL
- [決定](docs/DECISIONS.md)

線上版：<https://kio0420.github.io/parallel-taipei/>

在本機看網頁。需要 Rust、Python 3.12、Node 22.18 以上：

```sh
rustup target add wasm32-unknown-unknown
cd apps/web
npm ci
npm run data   # 跑模擬並產生重播檔
npm run dev
```

模擬板南線早上停駛，每位受影響的旅客輸出一列：

```sh
python3 pipeline/transit/bus_streets.py > /tmp/streets.json
zcat data/city/metro/od_calibration.csv.gz | cargo run --release -p city-cli -- metro data/city/metro/network.json \
  --close BL 07:30 09:30 --streets /tmp/streets.json --people /tmp/people.csv
```

產生合成市民，並和官方統計比較：

```sh
zcat data/city/population/zones.json.gz > /tmp/zones.json
zcat data/city/roads/network.json.gz > /tmp/roads.json
cargo run --release -p city-cli -- people /tmp/zones.json /tmp/roads.json --out /tmp/people.csv   # 約 170 MB
```

讓他們選擇怎麼去，再讓汽車與機車上路（1% 抽樣；`--sample 10` 是 10%，4 核心約 1.2 小時，同時跑兩組約 2 至 3 小時）：

```sh
zcat data/city/modes/modes.json.gz > /tmp/modes.json
cargo run --release -p city-cli -- day /tmp/zones.json /tmp/roads.json /tmp/modes.json --sample 100 --learn 40 --trips /tmp/trips.csv   # 約 10 分鐘；不加 --learn 只跑第一輪
cargo run --release -p city-cli -- drive /tmp/roads.json /tmp/trips.csv --sample 100   # 單獨跑一次道路
```

改變城市，再和原本的比（情境在 `scenarios/`，結果在 `data/results/scenarios.json`）：

```sh
cargo run --release -p city-cli -- day /tmp/zones.json /tmp/roads.json /tmp/modes.json --sample 100 --learn 40 \
  --scenarios scenarios/bl_peak_closure.json,scenarios/heavy_rain.json --out /tmp/cities
```

把設計頁匯出的公車交給精細版。先看它預期多少人會搭，再讓所有人重新學習 24 天：

```sh
cargo run --release -p city-cli -- day /tmp/zones.json /tmp/roads.json /tmp/modes.json --sample 100 --learn 40 \
  --try my_bus.json --scenarios my_bus.json --out /tmp/cities
```

重新產生展示影片（要有 Playwright 與 ffmpeg，網頁要先在本機開著）：

```sh
cd apps/web && node film.cjs http://localhost:5173
```

所有市民都是合成的；成品不使用任何 AI 或 LLM。
