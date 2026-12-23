# 工作規則
- 先讀 SPEC.md、docs/MODEL.md、docs/ASSUMPTIONS.md、docs/DECISIONS.md。
- 一次只做一個 T 編號，完成後跑全部測試。
- 新機制先在 tests/toy-cities 驗證，再用於台北資料。
- 不得編造資料、欄位、網址或校準結果。
- 沒有資料支持的參數一律登記到 ASSUMPTIONS.md。
- 檢驗資料不得用來調參。
- API 金鑰不得出現在程式碼、前端、紀錄檔或 commit。
- 合成市民不得包含看似真實的姓名或住址。
- 成品不得呼叫任何 AI 或 LLM 服務。

## 指令
- 核心測試：`cargo test`；送出前也跑 `cargo fmt --check` 和 `cargo clippy --all-targets -- -D warnings`
- 用真實資料跑捷運一天：見 docs/VALIDATION.md 最後的指令
- 網頁（在 `apps/web`）：`npm run check`、`npm test`、`npm run data`、`node test/replay.check.ts`、`npm run build`
- 測試：`python3 -m unittest discover -s tests -v`
- 洩漏檢查：`python3 scripts/check_secrets.py`
- 重抓樣本（只抓片段，存到不進版控的 `data/cache/`）：`python3 pipeline/inventory/fetch_samples.py`

## 資料注意
- 用捷運 OD 之前先讀 docs/DATA_INVENTORY.md 第 1 節：環狀線缺出站、轉乘站兩側站名不同、時段是出站時間（推論）。
