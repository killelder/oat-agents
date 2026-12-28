# Agent Lifecycle & Dispatch：補測前後涵蓋比較

量測日期：2026-12-28；操作者：AI。本文件僅涵蓋本人分工，測試與產品基準為 `cb9bab181657c3132691ec24069dc18c4fc6b869`。固定九個相關原始碼檔案的行覆蓋率由 **78.12%** 提升至 **81.81%**，增加 **3.69 個百分點**；新增執行 77 行。這是測試執行涵蓋的改善，不代表四項產品缺陷已修復。

## 公平比較的條件

補測前從指定 commit 的 git archive 建立臨時專案，執行所有原有 unit／integration tests；補測後只替換 tests/lifecycle.rs，加入兩個本分工的 regression／cleanup test target。產品 src、plugins、Cargo.toml、Cargo.lock 與 build.rs 皆維持基準內容。兩階段用相同 Rust 1.100.1、LLVM 23.1.5、RUSTFLAGS 與相同暫存專案位置，profile 各自收集、各自合併，未混入本人手動操作。

測試基準為全套原有測試，而非只跑原 lifecycle 13 項；量測輸出只納入下列固定九檔。所有其他測試保持原樣，以避免把既有團隊測試的涵蓋誤算為本分工新增。原有檔案內容逐一比對，並確認九檔各自的行分母在兩階段完全相同。

| 集合 | 實際測試結果 | 意義 |
| --- | --- | --- |
| 原版 unit／integration | 206 passed、0 failed、0 ignored | [before-tests.log](../test-results/agent-lifecycle-coverage/before-tests.log) |
| 加入本分工 14 項案例 | 216 passed、4 failed、0 ignored | [after-tests.log](../test-results/agent-lifecycle-coverage/after-tests.log)；共 220 項 |
| 本分工新增部分 | 10 passed、4 failed | 3 項結算＋4 項故障＋7 項成果保護，不重複計入既有案例 |
| 本人逐步 CLI 操作 | 四項故障重現＋一項成果保護 | 另見 [人工總表](../test-results/manual-lifecycle-summary.json)，未併入 coverage |

coverage 使用 cargo test --tests --no-fail-fast，不包含 doctests；一般完整套件另有 0 項 doctests，總案例數相同。測試程式仍會因四項故障回傳 101；量測工具在核對只有已知四項失敗後繼續產生 coverage，不將報表產生成功說成測試全部通過。

## 固定範圍的實測數字

| 指標 | 補測前 | 補測後 | 差異（百分點） |
| --- | --- | --- | --- |
| 行 | 1632/2089（78.12%） | 1709/2089（81.81%） | +3.69 |
| 函式 | 143/201（71.14%） | 147/201（73.13%） | +1.99 |
| region | 1966/2803（70.14%） | 2056/2803（73.35%） | +3.21 |

九檔合計使用 covered 總和除以 count 總和，不直接平均各檔百分比。行覆蓋率只計 LLVM 認定的可執行行，不是檔案總行數。函式／region 指標另列，不當作 branch coverage；本次未量測分支覆蓋率。Rust coverage 機制及工具版本相容性依據 [Rust 官方文件](https://doc.rust-lang.org/stable/rustc/instrument-coverage.html)。

| 固定檔案 | 補測前行覆蓋 | 補測後行覆蓋 | 差異（百分點） |
| --- | --- | --- | --- |
| src/commands/meta.rs | 225/243（92.59%） | 226/243（93.00%） | +0.41 |
| src/commands/role.rs | 338/368（91.85%） | 339/368（92.12%） | +0.27 |
| src/commands/dispatch.rs | 134/205（65.37%） | 144/205（70.24%） | +4.88 |
| src/commands/run.rs | 99/163（60.74%） | 136/163（83.44%） | +22.70 |
| src/launch/mod.rs | 152/189（80.42%） | 152/189（80.42%） | +0.00 |
| src/concurrency.rs | 107/145（73.79%） | 107/145（73.79%） | +0.00 |
| src/worktree.rs | 133/179（74.30%） | 147/179（82.12%） | +7.82 |
| src/store.rs | 360/387（93.02%） | 367/387（94.83%） | +1.81 |
| src/session/tmux.rs | 84/210（40.00%） | 91/210（43.33%） | +3.33 |

src/commands/run.rs 的改善對應 open Run 拒絕清理、dirty worktree 保留與安全移除；src/worktree.rs 對應 dirty／clean 與合併／未合併 branch 路徑。個別檔案的執行數字若未增加，也不能推論新斷言沒有價值：同一路徑上檢查重複通知、資料不變與可重試性，仍可能揭露原先未被檢查的錯誤。

## 十四項新增斷言的前後對照

下表比對基準版本的實際測試程式與本次新增斷言。補測前的缺口指「未直接驗證這組契約」，不等於完全沒有執行相關程式碼。這是依本次選定案例整理的清單，不把它當成所有需求的分母，也不宣稱情境涵蓋率為 100%。

| 案例 | 補測前的具體缺口 | 新增直接驗證 | 目前結果 |
| --- | --- | --- | --- |
| TC-R2-01 | 原有完整流程只回報預設 succeeded，未直接檢查 failed 結算。 | 失敗結算：狀態、報告、通知與事件一致 | PASS |
| TC-R2-02 | 原有啟動參數拒絕測試不能代替結算輸入拒絕與同一 Dispatch 重試。 | 非法 success 拒絕、資料不變，改 succeeded 可重試 | PASS |
| TC-R2-03 | 原有完整流程只結算一次，未比較重複結算前後資料。 | 已結算後拒絕覆寫及重複通知 | PASS |
| TC-AL-01 | 原有 finish 流程未在關閉後再次派送。 | closed Run 拒絕不限流角色派送 | FAIL |
| TC-AL-02 | 原有 concurrency 檢查 finish 丟棄原有 queue，未檢查關閉後新請求；本例先驗證 active=0。 | closed Run 拒絕有限流角色且不留等待項目 | FAIL |
| TC-AL-03 | 正常 fresh launch 與無效參數拒絕未模擬 new-session 中途失敗。 | tmux 啟動失敗後回滾 fresh worktree／branch 並可同名重試 | FAIL |
| TC-AL-04 | 正常結算通知與拒絕重複結算，均未模擬跨檔案部分寫入。 | inbox 寫入失敗修復後可重送完成通知 | FAIL |
| TC-S3-01 | 原完整流程使用 --force，未比較保留檔案、索引與指定 session 結束請求。 | release 保留 unstaged 修改，結果仍可取得 | PASS |
| TC-S3-02 | 原完整流程未製作 staged 成果，也未檢查索引內容。 | release 保留 staged 修改與 Git 索引 | PASS |
| TC-S3-03 | fingerprint 的 untracked 檢查是指紋測試，並非清理契約驗證。 | release 保留單一 untracked 檔案的原始位元組 | PASS |
| TC-S3-04 | 原完整流程呼叫 finish，但未比較三種成果內容。 | finish 與 clean 均保留 staged／unstaged／untracked 混合成果 | PASS |
| TC-S3-05 | 原流程涉及清理，但未直接檢查無 --force 的 1→0 邊界、branch 移除與 main 內容不變。 | 1 個修改恢復為 0 後可移除，main 不變 | PASS |
| TC-S3-06 | 原流程沒有建立及讀回 main 尚未包含的提交。 | 移除 worktree 後未合併提交仍可由 branch 取得，重複 clean 安全 | PASS |
| TC-S3-07 | 原流程在 finish 後結束，未檢查 open Run 執行 clean 的錯誤與無副作用。 | open Run 拒絕 clean，成果與生命週期紀錄不變 | PASS |

PASS／FAIL 使用受測行為是否符合驗收準則判定；FAIL 不代表測試未執行。原有 13 項 lifecycle 案例保留，目前三個相關 target 共 27 項：23 通過、4 失敗。實際 test function 與檔案名稱見 [機器可讀對照](../test-results/agent-lifecycle-scenario-comparison.json)。

## 重跑方式與證據

需 Python 3.12 以上、Git、既有 Rust／Cargo 與同工具鏈的 LLVM tools。腳本採 Rust 官方 instrument-coverage 流程，執行 cargo JSON artifacts 取得實際 test binaries，使用獨立 profraw 及 llvm-profdata／llvm-cov 產生報表。腳本不修改目前 checkout 的產品或測試檔，亦不清理既有 target。

```sh
rustup component add llvm-tools-preview
coverage_run_root=$(mktemp -d)
python3 tests/tools/agent_lifecycle_coverage.py \
  --output "$coverage_run_root/results" --jobs 2
```

輸出目錄必須尚不存在，以免覆寫證據。預設使用新的臨時 build directory；冷編譯及既有 install 測試的 release build 可能需要數分鐘。若要重用快取，--target-dir 僅指定專用 coverage cache，不使用平常的 build 目錄。腳本要求基準 206 項及補測後 220 項確實執行，也會比對新增四項失敗名稱。四項已知問題測試改標 `#[ignore]` 後，補測後階段以 `--include-ignored` 執行，量測集合不變；已保存的 comparison.json 與驗證 JSON 來自標記前的版本，其中的雜湊對應當時檔案。

第一輪工具開發曾因 copy2 保留時間戳而重用舊 lifecycle binary，少跑三項；該輪被排除並留在本機。最終工具改用 copyfile 更新檔案，並加入上述案例總數檢查，最終數字均來自重跑後正確的 206／220 項集合。

| 證據 | 用途 |
| --- | --- |
| [comparison.json](../test-results/agent-lifecycle-coverage/comparison.json) | 前後數值、來源雜湊、工具版本、固定範圍與測試總數 |
| [before-coverage.txt](../test-results/agent-lifecycle-coverage/before-coverage.txt)／[after-coverage.txt](../test-results/agent-lifecycle-coverage/after-coverage.txt) | LLVM 原生摘要 |
| [before-source-coverage.txt](../test-results/agent-lifecycle-coverage/before-source-coverage.txt)／[after-source-coverage.txt](../test-results/agent-lifecycle-coverage/after-source-coverage.txt) | 九檔逐行計數，可查哪些行尚未執行 |
| [量測腳本](../tests/tools/agent_lifecycle_coverage.py) | 可重跑的方法與完整性檢查 |

公開副本已替換絕對路徑；若移除末尾多餘空白行，處理雜湊另見 [格式紀錄](../test-results/evidence-formatting.json)。原始 profiles、binary 與未處理日誌留在本機臨時目錄，避免將大量機器相關編譯產物提交至 Git。

## 結論與限制

在產品未修改、範圍與分母固定的條件下，本分工新增 14 項案例，覆蓋 77 個先前未執行的可執行行，並重現四項原有測試未攔下的問題情境。案例的內容／事件一致性斷言與五項本人操作共同提供執行行數以外的品質證據。

本次未執行真實模型、真實 tmux 生命週期、mutation testing 或 branch coverage；九檔並不是整個專案，也不是生命週期所有間接依賴。未測並行寫入、崩潰及全部檔案狀態等限制見 [分工報告](agent-lifecycle-final-report.md)。不得用本表推算全專案覆蓋率、產品正確率或成績。
