# 人口資料包（T12）

由 `pipeline/population/population.py` 產生，不要手改。**裡面只有各區總數，沒有任何個人。** 來源、日期與 SHA-256 在 `data/manifests/population.json`；
地點、村里界與道路點來自 OpenStreetMap（© OpenStreetMap contributors，ODbL 1.0），義務見[道路資料包](../roads/README.md)。

```sh
pip install duckdb
python3 pipeline/inventory/fetch_samples.py --manifest population.json
python3 pipeline/roads/fetch_osm.py
python3 pipeline/population/population.py
python3 pipeline/transit/check_package.py
```

道路點用道路資料包的編號，所以道路重做後這份也要重做；檢查程式會發現不一致。

`zones.json.gz`：

- `zones`：41 區。`people`、`students`、`workers` 按 `ages` 的年齡層（以起始年齡表示）；`households` 是 1 人戶到 10 人以上的戶數；
  `villages` 是 `[戶籍人口, [可居住的道路點]]`；`work_to`、`school_to` 是平日前往各區的人數（在學依國小、國中、高中職、大專）；
  `schools`、`work`、`shop`、`leisure`、`errand` 是 `[道路點, 權重]`。
- `outside`：從外縣市來工作的人。`work_to` 的欄位順序是 41 區再接這三個縣市。
- `night`、`day`、`morning`、`afternoon`：信令統計原值，日間有兩份官方檔。

`report.json`：配合結果與缺口。
