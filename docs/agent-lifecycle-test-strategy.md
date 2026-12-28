# Agent Lifecycle and Dispatch Test Strategy

建立日期：2026 年 12 月 5 日。本次從目標與範圍重新規劃，後續執行結果將重新記錄。

## 受測基準

- 專案：oat-agents。
- 受測 revision：`cb9bab181657c3132691ec24069dc18c4fc6b869`。
- 工作分支：`test/agent-lifecycle`。
- 分工：Agent Lifecycle & Dispatch，包含 launching、dispatch、state transitions 與 error handling。
- 專案行為說明：[繁體中文 README](../README.zh-TW.md)。
- 規劃追蹤：[Issue #9](https://github.com/killelder/oat-agents/issues/9)。

## 測試目標

驗證 agent 從啟動、接受派送到完成或失敗的過程中，系統能正確記錄狀態、傳遞結果並處理資源清理。

## 優先驗證範圍

三個優先範圍；以下保留規劃及逐步驗證紀錄，完整交付版本另見 [本人分工報告](agent-lifecycle-final-report.md)。

| 編號 | 優先範圍 | 後續需定義的驗證內容 |
| --- | --- | --- |
| S1 | agent 正確啟動 | 啟動所需條件、成功判準與建立的執行資源 |
| S2 | 發生錯誤後能否復原 | 失敗時的狀態、錯誤回報及後續重試或復原方式 |
| S3 | 清理時保留使用者成果 | 清理條件、應保留的修改與驗證成果仍可取得的方法 |

狀態記錄與結果傳遞將配合上述範圍一起驗證。各案例的前置條件、操作、預期結果與判定依據在案例設計階段補齊。

## 風險評估（保留本人選定的最高優先順序）

2026 年 12 月 6 日，由使用者選定 R2 為最高測試優先順序，理由為：「需要讓使用者知道是否成不成功」。以下整理潛在影響與目前證據；最高優先順序反映使用者關切，其餘影響評級由 AI 依復原及成果遺失的影響整理。受控條件可重現不等於真實使用頻率。

| 編號 | 潛在風險 | 影響 | 測試優先順序 | 發生可能性 |
| --- | --- | --- | --- | --- |
| R1 | 啟動失敗後留下工作目錄或執行資源 | 中至高：同名重試受阻，或累積無用資源 | 高，AI 依復原影響評估 | new-session 故障條件可重現；真實頻率未量測 |
| R2 | 執行失敗後狀態或錯誤紀錄不正確 | 高：使用者無法判斷成功或失敗，影響後續處理與復原決策 | 最高，使用者選定 | closed Run／inbox 故障可重現；真實頻率未量測 |
| R3 | 清理資源時刪除尚未保存的修改 | 潛在嚴重度高：使用者可能遺失工作成果 | 高，AI 依成果價值評估 | 代表案例通過，非已確認遺失缺陷；其他狀態頻率未知 |

R2 的首批案例設計將涵蓋成功結算、失敗結算，以及拒絕非法結果值；驗證 Dispatch 的結算狀態、報告內容、Run inbox 通知與 workflow log 是否一致。其中失敗結算案例 TC-R2-01 已新增，且由使用者執行通過；非法值拒絕與合法重試案例 TC-R2-02 已依使用者設計撰寫，並由使用者執行通過；成功路徑的其餘補強仍在規劃中。結算狀態與 session 存活狀態分開驗證，不以終端是否結束推定結果。

## R2 第一個案例：失敗結果回報

| 項目 | 設計內容 |
| --- | --- |
| 案例 ID | TC-R2-01 |
| 對應風險 | R2：使用者無法正確判斷執行成功或失敗 |
| 前置條件 | 已建立 Run 與 member Dispatch，Dispatch 尚未結算 |
| 操作 | 執行 `dispatch done --outcome failed --report "無法完成測試：必要的輸入檔案不存在。"` |
| 狀態轉移 | 未結算 → 失敗結算 |
| 預期結果 | 指令回傳失敗結算結果；重新查詢得到 Failed 與原始報告；meta-agent 收到同一 Dispatch 的 member_done 通知與完整報告；workflow log 有該 Dispatch 的 agent_exit，outcome 為 failed |
| 設計依據 | CLI 的 Dispatch Done 說明、專案 glossary 的 Settle 定義，以及 ADR-0004 所定義的核心 workflow 責任；對照 src/commands/dispatch.rs 的 done/show 實作 |
| 自動化位置 | tests/lifecycle.rs 的 a_failed_dispatch_preserves_its_report_and_notifies_the_meta_agent |
| 測試限制 | 沿用 TestWorld 的模擬 tmux，不執行真實模型；以明確回報 failed 模擬工作失敗，未模擬程序崩潰或檔案系統寫入失敗 |
| 分工與狀態 | AI 協助設計及撰寫；使用者於自己的終端執行並回報結果。自動化案例已通過，人工驗收與使用者的結果分析另行記錄 |

此案例的 `done` 指令應成功記錄「工作失敗」；指令能否執行成功與 Dispatch 的工作結果是兩種不同判斷。此自動化案例呼叫 CLI 的 execute 入口，不驗證作業系統程序的 exit code。

### TC-R2-01 執行紀錄

| 項目 | 紀錄 |
| --- | --- |
| 日期 | 2026 年 12 月 6 日 |
| 指令 | `cargo test --locked --test lifecycle a_failed_dispatch_preserves_its_report_and_notifies_the_meta_agent -- --exact --nocapture` |
| 操作方式 | 使用者在自己的終端執行自動化案例 |
| 結果 | 1 passed；0 failed；0 ignored；0 measured；13 filtered out；測試耗時 0.20s |
| 證據 | 已核對[執行日誌](../test-results/r2-01-failed-report.log)，與使用者回報一致 |
| 結論範圍 | 在模擬 tmux 的隔離環境，明確回報 failed 時，本案例檢查的狀態、報告、通知及事件紀錄均符合預期；13 filtered out 表示其他案例此次未執行 |

### R2 輸入的等價分割草案

以尚未結算的有效 Dispatch 為前置條件，依 `--outcome` 的結果語意分組，選取各組的代表值。分組用來說明選例依據，不代表已驗證群組內的所有輸入。

| 群組 | 輸入集合或代表值 | 預期處理 | 目前狀態 |
| --- | --- | --- | --- |
| EP-R2-1 | `succeeded` | 接受並記錄成功結算 | 原有完整流程使用預設值；TC-R2-02 的合法重試明確使用 succeeded 並檢查狀態與報告，已通過 |
| EP-R2-2 | `failed` | 接受並記錄失敗結算 | TC-R2-01 已通過 |
| EP-R2-3 | 除上述兩個值以外的字串 | 拒絕非法值，不改變既有結算狀態與報告，也不發送結算通知或產生結算事件 | 使用者選定 success；TC-R2-02 已通過 |

未提供 `--outcome` 時，CLI 預設為 `succeeded`；與明確提供空字串分開處理。這是離散字串輸入，沒有數值上下界；後續另行分析未結算與已結算之間的狀態邊界，不硬套數值邊界測試。

## R2 第二個案例：非法輸入拒絕與合法重試

2026 年 12 月 6 日，使用者選定非法代表值 `success`，並提出預期：「明確拒絕此非法輸入，並回傳錯誤訊息，不記錄任何結算結果」，以及「維持未結算狀態，不改變任何相關資料，且仍可接受後續合法輸入進行結算」。AI 將此預期轉為以下可執行斷言；使用者已執行，結果及證據見下方紀錄。

| 項目 | 設計內容 |
| --- | --- |
| 案例 ID | TC-R2-02 |
| 對應風險與分割 | R2；非法值 EP-R2-3 的代表 success，搭配合法值 EP-R2-1 的 succeeded 重試 |
| 前置條件 | 同一個有效、尚未結算的 member Dispatch；初始 Run inbox 為空 |
| 操作 | 先以 outcome=success 與一份不應保存的報告呼叫 done；檢查錯誤與資料；再對同一 Dispatch 以 outcome=succeeded 及另一份報告呼叫 done |
| 拒絕預期 | INVALID_CLI_ARGUMENTS；訊息包含錯誤輸入及合法值；仍未結算且無報告；Run 與全部 Dispatch 記錄、workflow log 內容、inbox 空狀態及模擬 tmux 呼叫均不變 |
| 重試預期 | 成功結算，保存合法重試的新報告；meta-agent 只收到一筆對應的 member_done 通知；該 Dispatch 只有一筆 agent_exit，outcome 為 succeeded |
| 狀態路徑 | 未結算 → 非法輸入被拒絕，仍未結算 → 合法輸入，成功結算 |
| 自動化位置 | tests/lifecycle.rs 的 an_invalid_outcome_changes_nothing_and_allows_a_valid_retry |
| 測試限制 | 模擬 tmux；呼叫 execute 入口；比較上述資料的內容，不宣稱檢查所有檔案、檔案時間戳或作業系統程序的 exit code |
| 分工與狀態 | 使用者選輸入並定義拒絕、資料不變與可重試的預期；AI 撰寫測試。使用者執行通過 |

此案例結合等價分割、拒絕後無副作用的檢查，以及合法重試。它驗證非法輸入後的復原路徑，不代表已涵蓋啟動中途失敗或程序崩潰後的復原。

### TC-R2-02 執行紀錄

| 項目 | 紀錄 |
| --- | --- |
| 日期 | 2026 年 12 月 6 日 |
| 指令 | `cargo test --locked --test lifecycle an_invalid_outcome_changes_nothing_and_allows_a_valid_retry -- --exact --nocapture` |
| 操作方式 | 使用者在自己的終端執行自動化案例 |
| 結果 | 1 passed；0 failed；0 ignored；0 measured；14 filtered out；測試耗時 0.20s |
| 證據 | 已核對[執行日誌](../test-results/r2-02-invalid-outcome-retry.log)，與使用者回報一致 |
| 結論範圍 | 在隔離且模擬 tmux 的環境，success 被拒絕且受檢資料不變，同一 Dispatch 仍可接受 succeeded 並正確結算與通知；14 filtered out 表示其他案例此次未執行 |

目前原有 13 個 lifecycle 案例與新增 3 個案例共 16 個；TC-R2-01、TC-R2-02、TC-R2-03 均已由使用者個別執行通過，日誌已保存並核對。AI 已執行完整套件，其中 lifecycle 16 個案例一起執行全部通過；完整結果與新加入的四項失敗回歸另見下方紀錄。這些自動化結果不計為真實 session 的人工驗收。

## R2 第三個案例：重複結算不覆寫結果

2026 年 12 月 6 日，AI 對照程式與既有測試後提出重複結算的例子，使用者同意採用。此案例驗證已結算的 Dispatch 不能再次結算；第二次的 failed 是合法結果值，但該狀態下的操作不合法。

| 項目 | 設計內容 |
| --- | --- |
| 案例 ID | TC-R2-03 |
| 對應風險 | R2：重複回報造成結果矛盾、報告覆寫或重複通知 |
| 前置條件 | 有效且尚未結算的 member Dispatch |
| 操作 | 先以 outcome=succeeded、報告「第一次工作已完成」結算；再對同一 Dispatch 以 outcome=failed、報告「第二次回報」嘗試結算 |
| 預期錯誤 | 第二次回傳 already_settled，訊息指出對應 Dispatch 已結算 |
| 資料不變 | 原結果仍為 Succeeded、原報告仍為「第一次工作已完成」；Run 與全部 Dispatch 記錄、inbox 檔名及內容、workflow log 內容、模擬 tmux 呼叫均與第二次操作前相同 |
| 通知與事件 | meta-agent 只收到第一次結算的一筆 member_done 與原報告；該 Dispatch 只有一筆 agent_exit，outcome 為 succeeded |
| 狀態路徑 | 未結算 → 成功結算 → 第二次結算被拒絕，保持成功結算 |
| 設計依據 | CLI 說明要求 settle once；對照 src/commands/dispatch.rs 中 is_settled 與 ALREADY_SETTLED 的拒絕分支 |
| 自動化位置 | tests/lifecycle.rs 的 a_second_settlement_cannot_overwrite_the_first_result_or_duplicate_notifications |
| 測試限制 | 模擬 tmux、呼叫 execute 入口；順序執行兩次結算，不涵蓋兩個程序同時結算；本例只驗證先 succeeded 再 failed 的方向 |
| 分工與狀態 | AI 提出與撰寫，使用者同意採用並於自己的終端執行通過 |

TC-R2-02 驗證未結算時拒絕非法輸入後可以重試；TC-R2-03 驗證已結算後，即使再次提供合法結果值也必須拒絕。此為狀態轉移檢查，數值邊界分析仍另行規劃。

### TC-R2-03 執行紀錄

| 項目 | 紀錄 |
| --- | --- |
| 日期 | 2026 年 12 月 6 日 |
| 指令 | `cargo test --locked --test lifecycle a_second_settlement_cannot_overwrite_the_first_result_or_duplicate_notifications -- --exact --nocapture` |
| 操作方式 | 使用者在自己的終端執行自動化案例 |
| 結果 | 1 passed；0 failed；0 ignored；0 measured；15 filtered out；測試耗時 0.14s |
| 證據 | 已核對[執行日誌](../test-results/r2-03-repeat-settlement.log)，與使用者回報一致 |
| 結論範圍 | 在隔離且模擬 tmux 的環境，先 succeeded 再 failed 的第二次結算被拒絕，第一次結果與報告保留，未重複通知或記錄結算事件；15 filtered out 表示其他案例此次未執行 |

## 使用者指定的四個故障情境

2026 年 12 月 6 日，使用者指定驗證以下四項，AI 據此新增獨立測試檔：

| ID | 情境 | 對應範圍與風險 | AI 自動化結果 |
| --- | --- | --- | --- |
| TC-AL-01 | Run 關閉後仍啟動不限流角色 | S1、R2；關閉狀態與新啟動不一致 | 已重現，驗收斷言失敗 |
| TC-AL-02 | Run 關閉後仍接受派送，工作留在佇列 | S1／S2、R2；已關閉 Run 的工作無法啟動 | 已重現，active=0 仍入列，run wait 後仍等待 |
| TC-AL-03 | tmux 啟動失敗後留下 worktree 與 branch | S1／S2、R1；新建資源殘留與同名重試受阻 | 已重現，驗收斷言失敗 |
| TC-AL-04 | 通知寫入失敗後無法重送完成報告 | S2、R2；狀態已結算但通知與事件缺失 | 已重現，修復後重試為 already_settled |

[完整案例設計、AI 證據及人工操作指南](agent-lifecycle-regressions.md)。四項自動化情境與正式 CLI 路徑已由 AI 驗證；使用者已完成全部四項人工操作並提供本人影響分析，AI 已核對與保存證據。使用者提出的資源未回收、持續運算、錯誤分支交付及持續等待等影響推測，均與直接觀察結果分開記錄：TC-AL-02 尚未啟動，TC-AL-03 同名重試受阻，TC-AL-04 通知缺失但未實測長時間等待。人工 CLI 使用模擬 tmux，真實 session 的驗收仍另行記錄。前兩項可能共享根因，不以四個情境直接宣稱四個獨立缺陷。

### 2026-12-06 AI 整體驗證（歷史紀錄；最新結果見 S3 補強）

- `cargo build --locked --all-targets`：通過。
- `cargo test --locked --no-fail-fast`：209 passed、4 failed、0 ignored；失敗為 TC-AL-01 至 TC-AL-04。原有與先前新增的 lifecycle 16 個案例全部通過。
- `cargo clippy --locked --all-targets -- -D warnings`：通過。
- 證據：[去識別化完整套件日誌](../test-results/agent-lifecycle-full-suite-ai.log)、[驗證資訊與來源雜湊](../test-results/agent-lifecycle-verification-ai.json)。

上述為 AI 操作的自動化證據，與前面使用者逐項執行的紀錄分開歸屬。測試數量不代表程式碼覆蓋率，通過的控制案例也不抵銷四項故障情境的失敗結果。

## S3 補強：生命週期清理的成果保護

2026 年 12 月 28 日，依使用者授權補強本人分工，範圍限於 Agent Lifecycle & Dispatch。新增 [七個成果保護案例](../tests/agent_lifecycle_cleanup.rs)，詳細設計、邊界與可由本人操作的指南見 [成果保護測試](agent-lifecycle-cleanup-testing.md)。此批由 AI 設計及執行，七項全部通過；使用者亦回報七項自動化案例全部通過，尚未提供該次原始日誌，詳見 [本人回報](../test-results/agent-lifecycle-cleanup-user-report.json)。這次執行不增加逐步人工 CLI 驗收數量。最新完整套件為 216 passed、4 failed、0 ignored；失敗仍為 TC-AL-01 至 TC-AL-04。Build 與 Clippy 通過；[最新驗證紀錄](../test-results/agent-lifecycle-cleanup-verification-ai.json)另存以保留先前結果。

使用者另已親自完成一項結合未暫存修改與未追蹤檔案的人工成果保護情境 MAN-S3-01。release、finish、clean 後均保留內容與 Git 狀態；AI 已核對 [人工證據](../test-results/manual-s3-01/observation.json)，使用者已判定「符合原先的預期」；原因解說由 AI 提供。這項操作不宣稱涵蓋七項自動化案例的全部分割。

既有成果保護證據盤點涵蓋 lifecycle 完整流程、concurrency 的 release／finish 案例、worktree 的單元測試；也區分 fingerprint 的 dirty 測試與實際清理契約。本次未宣稱完成所有 integration／unit tests 的全面盤點。

| 項目 | 補測前的缺口 | 本次新增的證據 |
| --- | --- | --- |
| 未提交成果 | 原完整流程使用 --force，未檢查保留的內容與索引 | TC-S3-01／02／03 分別檢查 unstaged、staged、untracked；TC-S3-04 檢查混合狀態 |
| 後續清理 | 未確認 finish 與後續 clean 均不破壞保留成果 | TC-S3-04 重複查核檔案、索引、Git 狀態與分支 |
| 可移除的對照 | 只保留所有工作目錄也可能讓保護斷言通過 | TC-S3-05 檢查修改數從 1 變為 0 後能移除，main 不變 |
| 已提交但未合併的成果 | 缺少刪除 worktree 後仍可讀取提交的驗證 | TC-S3-06 保留 branch 與一個獨有提交，重複清理後仍可 git show |
| Run 清理狀態限制 | 未直接檢查錯誤操作不改變成果與紀錄 | TC-S3-07 檢查 open Run 拒絕 clean，Run／Dispatch、log 與 tmux 呼叫不變 |

這是案例涵蓋範圍的前後比較，不是程式碼行數覆蓋率。等價分割與 0／1 個變更檔案、0／1 個未合併提交的邊界已寫入詳細設計。尚未覆蓋 ignored files、並行清理、磁碟故障或真實模型／tmux；完整限制見上述文件。

### 需求與狀態轉移對照

| 本人分工內的需求／轉移 | 既有或新增的對應測試 | 證據與限制 |
| --- | --- | --- |
| 正常建立 Run／Dispatch 與工作位置 | lifecycle 原有正常啟動案例 | 真實 Git，模擬 tmux |
| 有空位直接啟動；滿額等待；settle／release 後啟動下一個 | concurrency 的 a_role_at_its_plugin_default_queues_and_starts_once_a_dispatch_settles、releasing_a_dispatch_starts_the_next_one_waiting | 既有案例；本次沒有將其計為新測試 |
| 未結算 → 成功／失敗，報告及通知一致 | lifecycle 完整流程、TC-R2-01／02 | 正常及非法輸入後重試 |
| 已結算 → 拒絕再次結算 | TC-R2-03 | 順序操作，未覆蓋並行寫入 |
| Run open → closed，丟棄既有 queued launch | concurrency 的 finishing_a_run_drops_what_is_still_queued | 既有案例 |
| Run closed → 拒絕新派送 | TC-AL-01／02 | 已重現不符合預期的行為，仍為失敗案例 |
| 啟動中途失敗 → 清理及可重試 | TC-AL-03 | 已重現清理缺口，仍為失敗案例 |
| 結算通知部分寫入失敗 → 修復後可重送 | TC-AL-04 | 已重現復原缺口，仍為失敗案例 |
| release／finish／clean → 成果保留或安全移除 | TC-S3-01 至 TC-S3-07 | 新增本分工的成果保護測試；不代表整個專案均已涵蓋 |

## 既有測試盤點

2026 年 12 月 5 日，執行 `cargo test --locked --test lifecycle -- --list`，列出 13 tests、0 benchmarks。`--list` 僅盤點案例；實際執行的通過回報另見下方基準執行紀錄。

| 案例分類 | 數量 | 目前檢查的內容 |
| --- | --- | --- |
| 正常啟動與起始位置 | 5 | meta Run、fresh worktree、預設 backend、既有 worktree，以及指定 commit 的新 worktree |
| 啟動 prompt 組成 | 1 | preamble、role protocol、角色指示與工作內容的順序 |
| 非法啟動參數與未知角色 | 4 | 不允許的 --from／--at、缺少來源、未知角色等拒絕結果 |
| 正常完整流程 | 1 | 派送、提問回覆、成功結算、release、finish 與 workflow 事件 |
| checklist 關聯 | 2 | 工作名稱關聯，以及格式錯誤的連結不改變狀態 |


### 對照本次優先範圍

| 範圍 | 這組案例已有的證據設計 | 後續需查核或補強的部分 |
| --- | --- | --- |
| S1 啟動 | 正常路徑、backend、worktree 與部分輸入檢查都有斷言 | 基準執行日誌已保存；後續驗證真實 session 與啟動失敗路徑 |
| S2 錯誤復原 | 非法輸入能被拒絕 | 拒絕輸入與失敗後復原分開設計；需查核啟動中途失敗的狀態、清理與重試 |
| S3 成果保護 | 原完整流程會呼叫 release 和 finish，但使用 --force | 已新增 TC-S3-01 至 TC-S3-07，直接檢查一般清理的成果保留、安全移除與重試；其他限制另列 |

上述缺口是本次的查核與設計方向，不直接認定為產品缺陷。此盤點僅針對 lifecycle 測試檔，尚未完成其他 integration tests 與單元測試的全面盤點。

## 基準執行紀錄

| 項目 | 本次紀錄 |
| --- | --- |
| 日期 | 首次回報：2026 年 12 月 5 日；保存日誌的重跑：2026 年 12 月 6 日 |
| 指令 | cargo test --locked --test lifecycle |
| 範圍 | 原專案 lifecycle integration test 的 13 個案例 |
| 操作方式 | 使用者自己的終端執行 |
| 回報結果 | 13 passed；0 failed；0 ignored；0 measured；0 filtered out；測試耗時 2.46s |
| 證據狀態 | 已核對使用者保存的[基準原始日誌](../test-results/lifecycle-baseline.log)，與本次對話回報一致 |

此基準用來比較後續測試補強的結果。完整專案測試、程式碼覆蓋率與真實 session 的人工驗收分別記錄，不由這 13 個案例的結果推算。

## 錯誤復原與成果保護盤點補充

基準版本的 src/store.rs 單元測試驗證 inbox 訊息送達／ack 後不再送達、舊 worker_done 名稱相容、reply 可取得，以及 Run／Dispatch record 的讀寫與命名；它們不能代替 dispatch done 部分寫入後的修復。concurrency 整合測試驗證正常 queue／drain 與 finish 丟棄等待項目。worktree 的原單元測試驗證命名，tmux 模組沒有本模組的 #[test]，主要由使用 recording stub 的 integration tests 間接執行。這份盤點加上十四項新增案例的前後斷言見 [涵蓋比較](agent-lifecycle-coverage-comparison.md)。

完成標準、完整結果、人工及 AI 分工與尚未覆蓋的情境，統一以 [本人分工報告](agent-lifecycle-final-report.md) 為交付摘要。此處的勾選表示已完成指定範圍的設計、盤點與證據整理，不表示所有可能錯誤都已測完或產品已修復。

## 固定範圍涵蓋量測

相同產品基準、固定九檔的行覆蓋率由 78.12% 提高至 81.81%（+3.69 個百分點）。基準 206 項通過，補測後 216 項通過、4 項失敗；每檔可執行行數分母相同，僅替換及新增本分工的測試。方法、逐檔數值、情境對照與未覆蓋範圍見 [涵蓋比較](agent-lifecycle-coverage-comparison.md)。

## 交付檢核

- [x] 完成 lifecycle 測試檔的初步盤點，確認 13 個案例的範圍。
- [x] 使用者執行 lifecycle 基準測試，回報全部通過。
- [x] 保存並核對基準測試的完整原始日誌。
- [x] 完成並核對 TC-R2-01、TC-R2-02、TC-R2-03 的個別自動化執行與日誌。
- [x] AI 完整套件執行包含原有與新增案例的 lifecycle 16 案例，全部通過並保存證據。
- [x] 依使用者指定實作四個故障回歸情境，AI 重現並保存失敗證據。
- [x] 使用者執行 TC-AL-01 人工 CLI 重現，AI 核對並保存去識別化證據。
- [x] 使用者提供 TC-AL-01 的本人分析，區分關閉後接受派送的證據與資源未回收的假設。
- [x] 使用者執行 TC-AL-02 人工 CLI 重現，AI 核對並保存去識別化證據。
- [x] 使用者執行 TC-AL-03 人工故障注入、資源查核與同名重試，AI 核對並保存證據。
- [x] 使用者執行 TC-AL-04 人工通知寫入故障、修復、重送及查詢，AI 核對並保存證據。
- [x] 使用者提供 TC-AL-02、TC-AL-03、TC-AL-04 的本人分析；原文與 AI 證據核對分開保存，影響假設尚待驗證。
- [x] 查核與本分工清理直接相關的 concurrency／worktree／fingerprint 既有案例，補強 S3 成果保護缺口。
- [x] 使用者回報 TC-S3-01 至 TC-S3-07 全部通過；已分開保存回報，原始執行日誌尚未核對。
- [x] 使用者完成 MAN-S3-01 的 release／finish／clean 成果保護操作，原始日誌已核對並保存去識別化副本。
- [x] 使用者對 MAN-S3-01 判定「符合原先的預期」；按原文保存為驗收判定，原因解說歸屬 AI。
- [x] 盤點本分工直接相關的 lifecycle／concurrency／worktree／store／tmux 案例與缺口；並行、崩潰等未覆蓋情境另列限制，不宣稱全專案全面盤點。
- [x] 完成條件式風險評估；R2 最高由使用者選定，其餘影響由 AI 評估；真實發生頻率未知，未捏造機率。
- [x] 設計並實作 R2 結果輸入的等價分割及 S3 成果保護的等價分割／0、1 邊界案例。
- [x] 整理本分工主要狀態轉移與案例對照，並記錄尚未涵蓋的限制。
- [x] 記錄 AI 撰寫／整體驗證、本人執行／選例／五項 CLI 操作及結果判定的歸屬；未執行的自由探索不計入完成成果。
- [x] 定義固定產品／檔案範圍的前後涵蓋量測與證據保存；交付標準及四項已知失敗見本人分工報告。

