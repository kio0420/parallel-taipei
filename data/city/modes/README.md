# 運具資料包（T13）

由 `pipeline/modes/mode_data.py` 產生，不要手改。裡面只有統計與班距，沒有任何個人。來源、日期與 SHA-256 在 `data/manifests/modes.json`。

```sh
python3 pipeline/inventory/fetch_samples.py --manifest modes.json   # 約 146 MB
python3 pipeline/modes/mode_data.py
python3 pipeline/transit/check_package.py
```

需要先有捷運、公車、道路與人口資料包；其中一個重做，這份也要重做。

`modes.json.gz`：

- `cars`、`motorcycles`：41 區的自用車與機車數，順序同 `zones`。新北只有全市總數，按人口分攤（A47）。
- `bikes`：`[站名, 經度, 緯度, 車柱, 車數, 城市]`，下載當下的快照。
- `rides`：臺北市借出的 YouBike 統計。`calibrate`（2026-10-13 至 16）只用來算騎乘速度；`validate`（10-27 至 30）只用來檢查。
- `surveys`：兩市運具比例（千分比）；新北另有通勤時間分布，只用來檢查。
- `transit`：捷運與公車路線在五個時段（`periods`，分鐘）的班距與站間秒數。

`report.json`：摘要。
