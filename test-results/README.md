# Agent Lifecycle & Dispatch 測試證據

本目錄只保存此分工的證據。產品基準為 cb9bab181657c3132691ec24069dc18c4fc6b869；操作者、日期、指令及限制見各 JSON 紀錄。原始臨時 lab 與編譯檔保留於本機；公開日誌中的絕對專案／lab／Cargo target 路徑已替換為佔位文字。部分公開副本僅另移除末尾多餘空白行，結果行與 Git 狀態的前導空白維持不變；原始／副本雜湊及處理清單見 [evidence-formatting.json](evidence-formatting.json)。

| 證據 | 用途與歸屬 |
| --- | --- |
| lifecycle-baseline.log | 使用者執行原有 13 個 lifecycle 案例 |
| r2-01／02／03 的 .log | 使用者個別執行新增結果回報案例 |
| agent-lifecycle-regressions-ai.log | AI 執行四項故障回歸，0 通過、4 失敗 |
| agent-lifecycle-full-suite-ai.log、agent-lifecycle-verification-ai.json | 2026-12-06 的歷史完整套件結果，209 通過、4 失敗 |
| agent-lifecycle-cleanup-ai.log | AI 執行七項成果保護案例，全部通過 |
| agent-lifecycle-full-suite-2026-12-28-ai.log、agent-lifecycle-cleanup-verification-ai.json | 加入成果保護案例的完整套件，216 通過、4 失敗；含來源 SHA-256 |
| agent-lifecycle-cleanup-user-report.json | 使用者回覆 all pass；未提供該次原始日誌，不能當作 AI 已核對的終端證據 |
| agent-lifecycle-cli-smoke-ai.json | AI 驗證操作指南與準備工具可用，不計本人操作 |
| manual-al-01～04/ | 使用者透過正式 CLI 重現四項問題；原文推測與 AI 證據核對分開 |
| manual-s3-01/ | 使用者完成 release／finish／clean 的成果保護情境，含 before／after 指紋及 Git 狀態 |
| manual-lifecycle-summary.json | 四項故障重現＋一項成果保護人工操作的總表 |
| agent-lifecycle-scenario-comparison.json | 十四項新增案例的前後斷言對照，10 PASS、4 FAIL |
| agent-lifecycle-coverage/ | AI 對相同產品、固定檔案範圍執行補測前後的 coverage 比較；數值與範圍以 comparison.json 為準 |

FAIL 表示案例發現受測行為不符合驗收預期，不可刪除或改寫證據以呈現全綠。測試集合有包含關係，不可把每份日誌的數量相加；新增 14 項測試、五項人工操作與完整套件數量是不同指標。

去識別化的 .sha256 檔含 `<LAB_ROOT>`，僅供閱讀及與 observation.json 比較，不可直接當作原機路徑執行。自動化測試使用真實 Git／檔案系統及 recording tmux stub，未啟動真實模型。詳細報告與重現方式見 [本人分工報告](../docs/agent-lifecycle-final-report.md)。
