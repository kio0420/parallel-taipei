# 道路資料包（T11）

**© OpenStreetMap contributors，採 [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/)。** `network.json.gz` 是由 OpenStreetMap 衍生的資料庫：
公開它，或公開使用它做出的成果時，要標示來源，並以 ODbL 提供這份衍生資料庫。這只及於道路資料，不及於程式碼。

由 `pipeline/roads/road_network.py` 產生，不要手改。來源、日期與 SHA-256 在 `data/manifests/roads.json`。來源約每週重建，重抓不會逐位元相同。

```sh
pip install duckdb
python3 pipeline/roads/fetch_osm.py       # 約 25 MB
python3 pipeline/roads/road_network.py
python3 pipeline/transit/check_package.py
```

範圍是經度 121.25–122.02、緯度 24.66–25.31：雙北、基隆與部分桃園、宜蘭。沒有依縣市界裁切。

`network.json.gz`：

- `classes`：`[道路等級, 每車道每小時輛數]`。
- `points`：`[經度, 緯度, 是否有號誌]`。
- `roads`：`[起點, 終點, 長度（10 公分）, 等級, 路名, 旗標, 順向, 逆向, 中間點]`。
  - 旗標：1 橋、2 隧道、3 兩者。路名 -1 表示沒有。
  - 順向、逆向是 `[車道數, 時速, 車種]`，車種 1 汽車、2 機車、3 都可；不能走是 0。
  - 中間點是經緯度乘 100,000，依序排成一列。

`import_report.json` 記錄每一級道路讀入與留下的公里數、用猜的比例，以及被移除的主要道路。
