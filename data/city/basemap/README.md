# 區界

| 檔案 | 內容 | 來源與授權 |
|---|---|---|
| `taipei_districts.json` | 臺北市 12 區，捷運頁的底圖 | 臺北市政府民政局，政府資料開放授權條款第 1 版。由 `pipeline/network/taipei_districts.py` 產生 |
| `districts.json` | 雙北 41 區，比較頁的底圖 | **© OpenStreetMap contributors，採 [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/)**，這份衍生資料也依 ODbL 提供。由 `pipeline/network/district_shapes.py` 產生 |

`districts.json` 的點對齊到約 120 公尺的格子，只適合畫圖，不能拿來判斷某個地址屬於哪一區。來源的日期與 SHA-256 在 `data/manifests/roads.json`（`osm_boundaries`）。
