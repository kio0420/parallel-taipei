# 平行台北

合成市民在臺北路網上過一天的模擬。規格見 [SPEC.md](SPEC.md)。

目前進度：M0 完成；M1 完成（T05 至 T07）：捷運的一天可以在瀏覽器播放。M2 進行中：雙北公車的路線、站位與平日班次已匯入（T08），站間行駛時間取自實際觀測（T09），還沒有加入模擬。

- [資料盤點](docs/DATA_INVENTORY.md)
- [資料年月](docs/DATA_VINTAGE.md)
- [假設](docs/ASSUMPTIONS.md)
- [模型](docs/MODEL.md)
- [模擬器評估](docs/SIMULATOR_EVALUATION.md)
- [檢驗](docs/VALIDATION.md)
- [捷運資料包](data/city/metro/README.md)
- [公車資料包](data/city/bus/README.md)
- [決定](docs/DECISIONS.md)

在本機看捷運的一天（需要 Rust、Python 3.12、Node 22.18 以上）：

```sh
cd apps/web
npm ci
npm run data   # 跑模擬並產生重播檔
npm run dev
```

所有市民都是合成的；成品不使用任何 AI 或 LLM。
