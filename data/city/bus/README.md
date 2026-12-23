# 公車資料包（T08）

由 `pipeline/transit/bus_network.py` 產生，不要手改。來源網址、日期、授權與 SHA-256 在 `data/manifests/bus.json`。
來源檔每天更新，舊版抓不回來，所以重跑會得到較新的班表，不會和這份逐位元相同。

```sh
python3 pipeline/inventory/fetch_samples.py --manifest bus.json   # 約 3.5 MB
python3 pipeline/transit/bus_network.py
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
  - `round`：從去程起點出發，跑完再走返程。**返程何時出發不在資料裡**，要等 T09 有行駛時間才能算。
  - `go`、`back`：只跑那個方向。
  - `listed` 是時刻表寫的；`from_headway` 是由班距推算的（A18）。

沒有的東西：

- 各站到站時間與行駛時間（T09）、道路線型、車型與載客量、票價。
- 上下車限制。原檔有 `pgp` 欄位，但許多路線的第一站標成只能下車，不可信，所以沒匯入。
- 半程與繞駛附屬路線自己的站序（A20）。
- `import_report.json` 的 `routes_gap`：10 條有營運時間、但平日沒有班次資料的路線（多數是預約公車）。
  `routes_not_on_weekdays`：28 條沒有平日營運時間的路線。
  263 條附屬路線沒有自己的班次，也沒有補。
