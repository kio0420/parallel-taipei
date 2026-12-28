# 平行台北

合成市民在臺北路網上過一天的模擬。規格見 [SPEC.md](SPEC.md)。

目前進度：M0 完成；M1 完成（T05 至 T07）：捷運的一天可以在瀏覽器播放。M2 完成（T08 至 T10）：匯入雙北公車的路線、班次與實際行駛時間；捷運停駛時，旅客會改搭公車、步行、等候或放棄，每個人都能追蹤。M3 進行中：T11 完成，汽車與機車可走的道路路網已清理。T12 完成，雙北 74 萬位合成市民（每人代表 10 人）各有一天的行程。T13 完成，市民會選擇步行、YouBike、公車、捷運、機車或汽車，車輛一起上路。T14 完成，市民會依前一天的路況反覆調整運具、路線與出發時間，直到穩定。T15 用公車行駛時間校準了道路車速，區域平均大致可信，單一路段仍差四成多。T16 用 5 個種子與三種抽樣比例重跑：運具比例穩定，平均行車時間要用 10% 抽樣。T17 把 SPEC 的目標逐項列出，網頁也看得到：**整個城市的模型大多沒有達到目標。捷運逐站逐時差 58%（目標 15%），離峰人次只有實際的三成五；車流量還沒有資料可檢驗。結果只能看方向。** M5 進行中：T18 完成 10 個內建情境（停駛、封橋、大雨、加班次、在家工作等）與「兩個台北」比較頁，列出誰受害、誰受益。T19 完成公車設計器：在地圖上畫一條公車，瀏覽器立刻給出標明「快速估計」的乘客、行車時間、所需車輛與重疊路線，也可以匯出給精細版重算。見 [VALIDATION.md](docs/VALIDATION.md)。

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

在本機看捷運的一天、「兩個台北」（`compare.html`）與「設計公車」（`design.html`）。需要 Rust、Python 3.12、Node 22.18 以上：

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

所有市民都是合成的；成品不使用任何 AI 或 LLM。
