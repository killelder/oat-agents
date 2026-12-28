# Agent Lifecycle & Dispatch 測試報告

日期：2026-12-28。這是軟體測試期末專題中，本人負責的 Agent Lifecycle & Dispatch 分工報告，供整併至全組報告；不包含其他組員功能的測試成果。

## 1. 專案與測試目標

受測開源專案 oat-agents 透過 Git worktree 與 tmux 管理 coding agents。一次 Run 包含 meta-agent 與被派送的 member Dispatch；member 透過 Run inbox 回報結果，workflow log 保存事件。Settle 表示記錄工作結果，release 表示釋放 Dispatch 的執行資源，finish 表示關閉 Run，這些操作不應混為同一狀態。

本分工目標是驗證 agent 從啟動、接受派送到完成或失敗的過程中，系統能正確記錄狀態、傳遞結果並處理資源清理。優先範圍為 S1 正確啟動、S2 錯誤後復原、S3 清理時保護使用者成果。

| 項目 | 基準與範圍 |
| --- | --- |
| 受測版本 | cb9bab181657c3132691ec24069dc18c4fc6b869 |
| 工作分支 | test/agent-lifecycle |
| 規劃追蹤 | [Issue #9](https://github.com/killelder/oat-agents/issues/9) |
| 產品修改 | 無；本分工新增測試、工具、證據與文件 |
| 自動化環境 | Linux；Rust／Cargo 1.100.1；真實 Git／檔案系統，recording tmux stub |
| 本人操作環境 | oat-testing Conda 環境，Python 3.12.16；Rust 工具鏈獨立於 Conda |
| 行為依據 | 專案 glossary、CLI 說明、ADR-0003／ADR-0004／ADR-0006，以及相關程式的契約註解；驗收預期仍需維護者 review |

## 2. Test Strategy Document

### 2.1 風險評估與優先順序

本人選擇 R2 為最高優先，理由是「需要讓使用者知道是否成不成功」。以下嚴重度與條件分析由 AI 協助整理；沒有以少量受控測試推估真實使用頻率。

| 風險 | 影響嚴重度與原因 | 發生可能性的證據／限制 | 測試處置 |
| --- | --- | --- | --- |
| R2 結果狀態、報告或通知不一致 | 高：使用者及 meta-agent 可能誤判完成情況，無法正確重試或推進流程 | closed Run 派送與 inbox 故障條件在隔離 fixture 中可重現；正常 failed／非法輸入／重複結算案例通過。真實觸發頻率未知 | 本人指定最高優先；TC-R2-01～03、TC-AL-01／02／04 |
| R1 啟動失敗後資源殘留 | 中至高：殘留 worktree／branch 導致同名重試受阻 | 僅 new-session 失敗即可重現；未量測真實 tmux 失敗頻率 | TC-AL-03；分別檢查資源殘留及恢復依賴後的重試 |
| R3 清理刪除未保存成果 | 潛在嚴重度高：可能遺失工作內容 | 本次 staged／unstaged／untracked 與未合併提交的代表案例通過；不能推論所有檔案狀態均安全 | TC-S3-01～07；增加實際內容、索引、分支可達性查核與人工驗收 |

### 2.2 等價分割

| 分割對象 | 代表群組／輸入 | 對應案例與判定重點 |
| --- | --- | --- |
| 結算輸入 | succeeded、failed、非法 success | TC-R2-01／02；接受合法值，拒絕非法值且無資料副作用，同一 Dispatch 可合法重試 |
| 結算狀態 | 未結算、已成功結算 | TC-R2-03；重複回報不能覆寫或重複通知。尚未涵蓋所有結果先後排列 |
| Run 與角色派送 | open／closed × 無限制／有限制角色 | 既有 concurrency 案例及 TC-AL-01／02；關閉後應拒絕新請求 |
| 工作位置 | fresh、existing --from、existing --at、非法參數組合 | 既有 lifecycle 13 案例；保留原有正常及拒絕路徑 |
| 清理成果 | clean、unstaged、staged、untracked、混合狀態；提交已合併／未合併 | TC-S3-01～06；內容保留與可移除的對照均需驗證 |
| 外部依賴 | 正常 tmux／new-session 失敗；正常 inbox／阻擋 inbox／修復 inbox | TC-AL-03／04；檢查失敗中途的狀態、清理與可重試性 |

分割說明代表值的選擇依據，沒有宣稱驗證每個字串、平台、角色與檔案型態。

### 2.3 邊界值與狀態轉移

以 0／1 個修改檔案驗證一般清理可移除與必須保留的界線（TC-S3-01～05）；以 0／1 個 main 尚未包含的提交驗證 branch 可刪除與必須保留的界線（TC-S3-05／06）。既有 concurrency 測試亦涵蓋 limit=1 時 active=0 可啟動、active=1 時下一請求等待，再於 settle／release 後啟動；這部分屬既有成果，不計為本次新增。

狀態轉移包括：未結算→成功／失敗、非法輸入拒絕→仍未結算→合法重試、已結算→拒絕重複結算、open→closed、closed→拒絕新派送、啟動失敗→回滾→重試，以及結算部分寫入失敗→修復→重送。open／closed 是離散狀態分割，不硬稱為數值邊界。詳細轉移對照與案例設計見 [測試策略](agent-lifecycle-test-strategy.md)。

### 2.4 案例設計與判定依據

每個新案例都有前置條件、輸入／故障注入、預期結果、實際結果及證據。主要判定不只依賴命令成功：同時檢查 Dispatch 的結果與 report、Run inbox 的通知、workflow log 的事件、實際 Git worktree／branch、檔案內容及索引。拒絕操作則比較操作前後的資料，避免錯誤輸入產生副作用。

故障注入僅令 tmux 的 new-session 失敗，保留正常的前置啟動作為對照。通知故障則將空 inbox 目錄暫存，原路徑改為檔案，再恢復原目錄；這種注入不依賴 chmod，避免以高權限執行時故障沒有生效。所有操作在臨時 repository 與隔離 state 中進行。

### 2.5 測試完成標準

本分工的交付標準是：新增案例可重跑，四項已知失敗清楚列出，其他檢查通過，人工與 AI 證據分開歸屬，文件及來源雜湊一致。它不等於產品已修復或可無條件合併。完整 cargo test 仍因四項已知回歸案例回傳 101；維護者 review 時需看到此結果，不能移除斷言或忽略失敗以取得全綠。

> 更新（2026-12-28，PR #28 協作修改）：四項已知問題測試 TC-AL-01～04 已標記為 `#[ignore = "bug: ..."]`，追蹤於 [#29](https://github.com/killelder/oat-agents/issues/29)（TC-AL-01、02，可能同一根因）、[#5](https://github.com/killelder/oat-agents/issues/5)（TC-AL-03）、[#30](https://github.com/killelder/oat-agents/issues/30)（TC-AL-04）；測試本體與斷言未改，問題尚未修復。本分支的預設套件因此為 216 通過、0 失敗、4 ignored；加上 `-- --ignored` 仍會重現四項失敗（exit=101）。本文其他段落的「216 通過、4 失敗」是標記前的原始執行紀錄，予以保留。

## 3. 自動化結果與涵蓋改善

原 lifecycle 基準 13 個案例由本人執行全部通過。新增 14 個案例：結果回報／拒絕處理 3 項、故障回歸 4 項、成果保護 7 項。既有 13 項保留，因此三個相關 integration test target 合計 27 個案例，23 通過、4 失敗。

| 測試集合 | 通過 | 失敗 | 證據與歸屬 |
| --- | --- | --- | --- |
| 原 lifecycle 基準 | 13 | 0 | [本人執行日誌](../test-results/lifecycle-baseline.log) |
| 結果回報補強 TC-R2-01～03 | 3 | 0 | 本人逐項執行，三份日誌已核對 |
| 故障回歸 TC-AL-01～04 | 0 | 4 | AI 自動化執行；本人另完成正式 CLI 人工重現 |
| 成果保護 TC-S3-01～07 | 7 | 0 | [AI 日誌](../test-results/agent-lifecycle-cleanup-ai.log)已保存；本人回報 all pass，該次原始終端日誌尚未提供 |
| 加入全部補測的完整套件 | 216 | 4 | [AI 完整套件日誌](../test-results/agent-lifecycle-full-suite-2026-12-28-ai.log)；0 ignored |

表內集合有包含關係，不可相加。新增的 10 項通過案例不抵銷 4 項失敗，也不能將 216 個通過案例全算為本人新增。

固定九檔行覆蓋率由 1632/2089（78.12%）提高至 1709/2089（81.81%），增加 3.69 個百分點、77 個先前未執行行。基準全套實測 206 通過；補測後 216 通過、4 失敗。

補測前後的情境斷言、固定檔案範圍的實測覆蓋率、量測方法及可重跑指令另列於 [涵蓋比較](agent-lifecycle-coverage-comparison.md)。測試數量、案例涵蓋與程式碼執行覆蓋率是不同指標；行覆蓋率上升不代表產品行為已正確。

## 4. 四項問題情境與實際影響

| 案例 | 實際觀察 | 證據支持的影響與限制 |
| --- | --- | --- |
| TC-AL-01 | Run 已 closed，unlimited role fire 仍成功並建立新 Dispatch／呼叫啟動 | 關閉狀態與派送入口不一致。未證明關閉前舊資源未回收 |
| TC-AL-02 | Run 已 closed，active=0、limit=1 仍接受請求，run wait 後留在 queue | 工作被接受卻未啟動；未證明模型持續運算或消耗運算資源。timeout-ms=0 不是長時間卡住的量測 |
| TC-AL-03 | new-session 失敗後 worktree／branch 仍存在，正常依賴恢復後同名重試失敗 | 資源殘留直接妨礙重試。未觀察到工作交付至錯誤 branch |
| TC-AL-04 | done 失敗但已儲存 Succeeded／report；修復 inbox 後重送遭 already_settled 拒絕，沒有完成通知與對應結算事件 | meta-agent 無法取得該次完成通知，可能無法推進流程；尚未實測無限等待 |

前兩項可能共享缺少 closed Run 派送入口檢查的根因，不直接聲稱有四個獨立根因。程式分析顯示，啟動路徑在建立 worktree 後若 tmux 失敗，缺少對應回滾；done 則先保存結算、後寫 inbox／事件，可能產生部分寫入。這些是依程式及重現結果提出的根因分析，尚無維護者確認或修復後證據。詳細設計、輸出及本人原始看法見 [故障紀錄](agent-lifecycle-regressions.md)。

## 5. 本人操作與人工驗收

本人完成四項故障重現及一項成果保護驗收，全部透過正式 CLI binary 操作；Git 與檔案系統是真實執行，tmux 使用 stub。一項混合情境的人工操作不等同於七項自動化成果保護案例均逐項人工驗收。

| 人工案例 | 本人參與與判定 | 證據 |
| --- | --- | --- |
| TC-AL-01 | 操作關閉後派送，提出狀態矛盾與資源清理疑慮 | [紀錄](../test-results/manual-al-01/observation.json) |
| TC-AL-02 | 操作關閉後入列與 wait，提出工作／資源風險推測 | [紀錄](../test-results/manual-al-02/observation.json) |
| TC-AL-03 | 注入啟動失敗，查 worktree／branch，恢復後同名重試 | [紀錄](../test-results/manual-al-03/observation.json) |
| TC-AL-04 | 注入 inbox 故障，查部分寫入，恢復後重送與查通知 | [紀錄](../test-results/manual-al-04/observation.json) |
| MAN-S3-01 | 修改 README.md、新增 draft.txt，逐步執行 release／finish／clean，核對 SHA-256 與 Git 狀態；本人判定「符合原先的預期」 | [紀錄](../test-results/manual-s3-01/observation.json) |

MAN-S3-01 三次清理均回傳 removed=false 與未提交修改的保留原因，兩個檔案內容及未暫存／未追蹤狀態一致。清理成功與保留成果可同時成立；此原因解說由 AI 提供，本人回覆的是接受預期的判定。該測試使用的文字亦採用 AI 建議，未聲稱為本人獨立設計資料。原始日誌在本機 lab 留存，公開副本已替換絕對路徑。

## 6. AI 協助與反思

本人選擇測試目標、優先範圍及 R2 最高優先，指定非法輸入 success 與合法重試 succeeded 的預期，選定四個故障情境，執行基準及補測，並親自完成上述五項 CLI 操作與結果判讀。AI 閱讀程式、提出補強建議、撰寫新增測試與準備／量測工具，執行完整套件、核對證據並整理報告。新增測試程式碼由 AI 撰寫。

AI 提高了跨檔案一致性斷言與故障重現的整理效率，但產生的案例仍需要驗收依據、正向對照與結果核對。過程中曾修正 limited-role fixture：先完成並釋放對照 member，再關閉 Run，確保 active=0，避免把原有佔用誤當作關閉後仍入列的原因。通知故障修復也需確定原 inbox 已恢復，才能判斷重送失敗。Coverage 工具第一輪曾因保留檔案時間戳而重用舊測試 binary；該輪已排除，修正複製方式並加入 206／220 項執行總數檢查後才採用最終數字。

本人提出的「資源未回收」、「持續運算」、「錯誤分支交付」及「一直空等」不全是已確認結果。報告將原文、可直接觀察的事實與 AI 的證據限制分開；這比只接受 AI 的 PASS／FAIL 或只計算測試數量更能說明測試品質。

## 7. 可重現方式與交付索引

一般開發環境需 Rust／Cargo、Git、Unix shell 與 Python 3.12 以上。自動化使用 fake tmux，不需模型帳號、API key 或真實 tmux server。Cargo 使用 --locked，不變更產品依賴。

```sh
cargo test --locked --test lifecycle
cargo test --locked --test agent_lifecycle_cleanup
cargo test --locked --test agent_lifecycle_regressions -- --ignored --nocapture
cargo test --locked --no-fail-fast
cargo build --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
sh .github/scripts/check-dev-docs.sh
sh .github/scripts/check-license-headers.sh
```

第三個指令預期出現四項失敗，exit=101；這是本次提交的故障重現證據。完整套件預期 216 通過、0 失敗、4 ignored；ignored 不表示通過或已修復。前兩個 target 預期分別 16／7 項通過。操作指南見 [四項故障重現](agent-lifecycle-regressions.md)與 [成果保護驗收](agent-lifecycle-cleanup-testing.md)。不需刪除或修改自己的正式 repository 成果。

| 交付物 | 位置 |
| --- | --- |
| 測試策略與狀態對照 | [agent-lifecycle-test-strategy.md](agent-lifecycle-test-strategy.md) |
| 結算、故障與成果保護程式 | [lifecycle.rs](../tests/lifecycle.rs)、[agent_lifecycle_regressions.rs](../tests/agent_lifecycle_regressions.rs)、[agent_lifecycle_cleanup.rs](../tests/agent_lifecycle_cleanup.rs) |
| 人工環境準備工具 | [agent_lifecycle_manual.rs](../examples/agent_lifecycle_manual.rs) |
| 測試涵蓋前後比較與重跑方式 | [agent-lifecycle-coverage-comparison.md](agent-lifecycle-coverage-comparison.md) |
| 自動化驗證資訊 | [agent-lifecycle-cleanup-verification-ai.json](../test-results/agent-lifecycle-cleanup-verification-ai.json) |
| 人工操作總表 | [manual-lifecycle-summary.json](../test-results/manual-lifecycle-summary.json) |
| 可供口頭回報的進度摘要 | [agent-lifecycle-progress-2026-12-06.md](agent-lifecycle-progress-2026-12-06.md) |

## 8. 限制與協作狀態

本分工尚未修復四項故障，不宣稱真實模型或 tmux session 已通過端到端驗收。未覆蓋並行 settlement／cleanup、程序崩潰、ignored files、submodule、所有符號連結及磁碟故障；成果保護的通過只適用於選定案例。Coverage 的執行行數不等於分支涵蓋率，也不能證明斷言能發現每種錯誤；本次未執行 mutation testing。

Issue #9 與本分支作為規劃及版本紀錄。這次交付可供 push、建立 PR 及請組員 review；不宣稱 PR 已建立、有人審查、維護者接受或全組的 GitHub 協作要求已全部完成。後續 PR 應明列四項已知失敗，將修復與修復後重跑作為後續工作。全組提案、其他成員紀錄、期末投影片及合併審查須由團隊另外整併。
