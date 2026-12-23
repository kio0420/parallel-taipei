# 捷運資料包（T05）

由 `pipeline/transit/` 產生，不要手改。來源網址、日期、SHA-256 在 `data/manifests/metro.json`；
資料來自臺北大眾捷運股份有限公司，依[政府資料開放授權條款第 1 版](https://data.gov.tw/license)使用。

```sh
python3 pipeline/inventory/fetch_samples.py --manifest metro.json   # 約 630 MB
python3 pipeline/transit/metro_network.py
python3 pipeline/transit/metro_demand.py
python3 pipeline/transit/check_package.py
```

| 檔案 | 內容 |
|---|---|
| `network.json` | 120 站、12 種行駛模式的站間與停站秒數、平日班距範圍、轉乘分鐘。`source` 為 `assumed` 的是假設 |
| `od_calibration.csv.gz` | 2026 年 11 月第 1、3 週的平日平均，含補上的環狀線旅次（`estimated` = 1） |
| `od_validation.csv.gz` | 同月第 2、4 週，只有原始紀錄。**不得用來調參** |
| `fill_report.json` | 補了多少，以及補法的回測誤差 |

- `exit_hour` 是**出站**的小時，5 到 25；24、25 是隔天的 00、01 時。
- `riders` 是每日平均人次，所以有小數。
- 班距表只有範圍，沒有時刻表。行駛模式只列一個方向，反向視為相同。
- `板橋` 是板南線，`Y板橋` 是環狀線，兩站步行 11 分鐘。
