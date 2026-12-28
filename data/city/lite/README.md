# 快速模型的城市（T19）

**© OpenStreetMap contributors，採 [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/)。** `town.bin.gz` 內的道路由 OpenStreetMap 衍生，這份衍生資料也依 ODbL 提供。
公車、捷運與人口的來源、日期與 SHA-256 見 `data/manifests/`，依政府資料開放授權條款第 1 版使用。

| 檔案 | 內容 |
|---|---|
| `town.bin.gz` | 精細版學到穩定的一天，濃縮成 500 個交通分區、分區間的旅次與運具比例，加上道路、公車與捷運。格式見 `crates/city-lite/src/pack.rs` |
| `names.json` | 公車路線名稱、捷運站名與位置 |
| `example.json` | 網頁的範例路線，不是建議開設的路線 |

裡面沒有任何一位市民，只有加總後的模擬結果，不是真實旅次。不要手改；重新產生：

```sh
cargo run --release -p city-cli -- day /tmp/zones.json /tmp/roads.json /tmp/modes.json --sample 100 --learn 40 --seed 1 --lite /tmp/town.bin > /dev/null
cargo run --release -p city-cli -- day /tmp/zones.json /tmp/roads.json /tmp/modes.json --sample 100 --learn 40 --seed 2 --try 測試路線,… --out /tmp/tried > /dev/null
cargo run --release -p city-cli -- lite /tmp/town.bin 測試路線… > /tmp/quick.jsonl
python3 pipeline/lite/against_full.py collect /tmp/town.bin /tmp/quick.jsonl /tmp/tried 測試路線目錄
```

測試路線由 `city-cli lite TOWN --made-up 16 目錄` 產生。比較結果在 `data/results/lite.json`。
