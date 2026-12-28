# PR 標題

test: expand agent lifecycle and dispatch verification

# PR 內容

Agent Lifecycle & Dispatch 原有測試缺少結算拒絕後的資料一致性、啟動／通知故障後復原，以及一般清理時保留未提交成果的直接驗證。新增 14 項案例，檢查狀態、報告、inbox、workflow log、worktree／branch 與檔案內容；另附五項本人 CLI 操作證據、補測前後涵蓋比較及分工報告。

本提交保留四項可重現的失敗案例：closed Run 仍接受兩種角色派送、tmux 啟動失敗後留下 fresh worktree／branch，以及 inbox 寫入失敗後無法重送完成通知。產品程式與依賴未修改，尚未修復以上問題；前兩項可能共享根因，不視為四個獨立根因。需審查案例的驗收依據，並另安排修復與修復後驗證。

驗證：

- `cargo build --locked --all-targets`：通過。
- `cargo clippy --locked --all-targets -- -D warnings`：通過。
- `cargo test --locked --test lifecycle`：16 通過。
- `cargo test --locked --test agent_lifecycle_cleanup`：7 通過。
- `cargo test --locked --no-fail-fast`：216 通過、4 失敗、0 ignored；失敗均為上述故障回歸。
- dev-docs、license headers、`git diff --check`：通過。

完整測試含已知失敗，因此 PR 的 Rust CI 預期無法全綠。測試使用 recording tmux stub，真實 Git／檔案系統，未驗證真實模型工作。新增程式由 AI 協助撰寫；本人選定範圍／案例、執行測試與人工操作，歸屬與證據限制另列於報告。

報告：`docs/agent-lifecycle-final-report.md`。涵蓋比較：`docs/agent-lifecycle-coverage-comparison.md`。證據索引：`test-results/README.md`。

Related to #9.

---

此檔為本機準備的 PR 描述，並非 PR 已送出或已通過 review 的證據。貼至 GitHub 時使用分隔線上方的內容；請組員實際審查斷言、故障注入與證據，再回覆 review。
