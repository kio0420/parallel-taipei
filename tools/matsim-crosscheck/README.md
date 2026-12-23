# MATSim 對照

在玩具路網上跑 MATSim 2025.0，當作自製核心的外部基準。只供開發時對照，不是成品的一部分，CI 也不跑。

需要 Java 21 和 Maven：

```sh
mvn -q compile dependency:build-classpath -Dmdep.outputFile=target/cp.txt
java -cp target/classes:$(cat target/cp.txt) CrossCheck chain target/chain
python3 compare.py target/chain/leave.csv
java -cp target/classes:$(cat target/cp.txt) CrossCheck bus target/bus        # 看 RESULT 那行
java -Xmx10g -cp target/classes:$(cat target/cp.txt) CrossCheck grid target/grid 100000   # 計時
```

`chain` 的輸出已存成 `tests/toy-cities/chain/matsim_leave.csv`，跑測試不需要 Java。

MATSim 採 GPL（第 2 版或更新版）。`CrossCheck.java` 使用它的函式庫；不要把 MATSim 的程式碼複製到 `crates/`。
