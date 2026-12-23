# 公車資料包（T08、T09）

由 `pipeline/transit/bus_network.py` 產生，不要手改。來源網址、日期、授權與 SHA-256 在 `data/manifests/bus.json`。
來源檔每天更新，舊版抓不回來，所以重跑會得到較新的班表，不會和這份逐位元相同。

```sh
python3 pipeline/inventory/fetch_samples.py --manifest bus.json   # 約 3.5 MB
python3 pipeline/transit/bus_network.py
python3 pipeline/transit/bus_times.py ARCHIVE TRIP_RANGE.json    # 要先 pip install duckdb
python3 pipeline/transit/check_package.py
```

| | 臺北市 | 新北市 |
|---|---:|---:|
| 平日有班次的路線 | 398 | 620 |
| 每日單向車次，時刻表列出 | 10,118 | 10,079 |
| 每日單向車次，由班距推算 | 15,788 | 12,836 |
| 只有一個方向的路線 | 10 | 196 |

共 11,456 個站位。同一根站牌在兩市的資料中編號相同，已合併。

`network.json.gz`：

- `places`：站位編號 → `[站名, 經度, 緯度]`。
- `routes[].stops`：`[去程站位, 返程站位]`；只有一個方向的路線只有一項。
- `routes[].departures`：起點發車時刻，單位是 00:00 起算的分鐘，1440 以上是隔天凌晨。
  - `round`：從去程起點出發，跑完再走返程。**返程何時出發不在資料裡**，由模擬在車子跑完去程後決定（A23）。
  - `go`、`back`：只跑那個方向。
  - `listed` 是時刻表寫的；`from_headway` 是由班距推算的（A18）。

`times.json.gz`（T09）：站間行駛秒數，從離站到下一站進站，**不含停站**。

- `routes[路線][方向][時段]` 是 `[秒數清單, 來源字串]`，每段路一個數字和一個字母，順序與 `stops` 相同。
- 時段：`am` 07:00–09:30、`noon` 12:00–13:00、`pm` 17:00–19:30。其他時間用 `noon`（A21）。
- `ride[城市][時段]` 是 `[通常, 最慢一成]`：整趟行駛時間對各段加總的倍數。各段都用中位數，加總會低估約 4% 至 7%，要乘上第一個數字。
- 每段的來源，依優先順序：

| 字母 | 來源 | 早上 | 中午 | 傍晚 |
|---|---|---:|---:|---:|
| `o` | 這條路線自己的觀測 | 62% | 35% | 61% |
| `s` | 其他路線在同一對站位的觀測 | 24% | 39% | 25% |
| `w` | 其他時段的觀測，按時段差異換算 | 2% | 15% | 2% |
| `d` | 沒有觀測，由直線距離推估 | 12% | 12% | 12% |

`ARCHIVE` 是 `taipei-bus-pulse` 的 `tbp-daily` 產物解壓後的目錄，`TRIP_RANGE.json` 是它的 `web-gamma/analysis/trip-range.json`。
輸入檔的 SHA-256 在 `times_report.json`。產物只保留 90 天，但每天會重新上傳，舊日期會一直留在裡面。

沒有的東西：

- 停站秒數（A22）、道路線型、車型與載客量、票價。
- 上下車限制。原檔有 `pgp` 欄位，但許多路線的第一站標成只能下車，不可信，所以沒匯入。
- 半程與繞駛附屬路線自己的站序（A20）。
- `import_report.json` 的 `routes_gap`：10 條有營運時間、但平日沒有班次資料的路線（多數是預約公車）。
  `routes_not_on_weekdays`：28 條沒有平日營運時間的路線。
  263 條附屬路線沒有自己的班次，也沒有補。
