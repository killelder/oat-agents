# Agent Lifecycle & Dispatch：成果保護測試

更新日期：2026-12-28（Asia/Taipei）。本文件只涵蓋本分工的 Dispatch release、Run finish 與清理流程；不涵蓋其他組員的功能。產品基準為 `cb9bab181657c3132691ec24069dc18c4fc6b869`，產品程式未修改。

## 缺口與設計依據

原有 `tests/lifecycle.rs::a_run_goes_from_delegation_to_finish` 使用 `dispatch release --remove-worktree --force`，沒有直接檢查一般清理能否保留成果。`src/worktree.rs` 原有兩個單元測試檢查字串清理及 branch／worktree 命名，沒有執行成果保護的 Git 操作。`tests/concurrency.rs` 有 release 後啟動排隊工作、finish 後丟棄排隊工作的案例，但未檢查保留下來的檔案或 Git 索引。`src/env/fingerprint.rs` 的 dirty／untracked 測試用於指紋計算，不能當作清理成果保護的證據。

預期行為依據：專案 glossary 將 settle、release 與 Run 結束分開；ADR-0004 說明核心對生命週期的責任；CLI 的 release／clean 說明及 `src/commands/run.rs::clean_run`、`src/worktree.rs::remove_worktree` 的行為契約指出，一般清理保留未提交修改，分支僅在 base 已包含其提交時刪除。此測試以這些契約作為驗收依據，未經外部維護者確認的部分仍須在 PR review 中審查。

## 等價分割、邊界與案例

共同前置條件：使用隔離的臨時 Git repository，建立真實 plugin snapshot、Run 與 fresh-start member Dispatch。tmux 使用 recording stub。除 TC-S3-07 外，先明確結算 member，再 release；需要關閉 Run 的案例另執行 finish。所有操作皆不帶 `--force`。

| ID | 測試名稱（tests/agent_lifecycle_cleanup.rs） | 輸入與操作 | 主要預期 |
| --- | --- | --- | --- |
| TC-S3-01 | release_preserves_unstaged_changes_without_force | 一個 tracked 檔案有未暫存修改；release --remove-worktree | 回傳 released=true、removed=false 與保留原因；檔案、索引、分支及結果報告不變，仍請求結束該 session |
| TC-S3-02 | release_preserves_staged_changes_and_the_index_without_force | 一個 tracked 檔案的修改已 git add；release --remove-worktree | 保留工作目錄與 staged 版本，不清除索引或覆寫報告 |
| TC-S3-03 | release_preserves_an_untracked_file_without_force | 只有一個 untracked 檔案，含 NUL 位元組；release --remove-worktree | 單一未追蹤檔案也足以阻止一般移除，內容逐位元組保留 |
| TC-S3-04 | finish_and_clean_preserve_staged_unstaged_and_untracked_work | 同一檔案同時有 staged 與 unstaged 版本，另有 untracked 檔案；finish 後再次 run clean | Run 關閉，但每次清理均回報保留，兩個 README 版本與 draft 內容不變 |
| TC-S3-05 | clean_removes_a_clean_worktree_and_merged_branch_after_an_earlier_keep | 一個修改造成 finish 保留；只在 fixture 中恢復原檔案，使修改數變為零，再 run clean | 移除乾淨 worktree 與已被 main 包含的分支，main 內容與提交不變 |
| TC-S3-06 | clean_keeps_unmerged_commits_reachable_after_worktree_removal_and_retry | finish 保留修改後，於 fixture 提交一個尚未合併的 commit；run clean 兩次 | 移除乾淨 worktree，但分支仍指向該 commit，git show 可取得成果，main 不變，重複清理仍可取得成果 |
| TC-S3-07 | clean_rejects_an_open_run_without_changing_work_or_lifecycle_records | Run 尚未關閉，執行 run clean | RUN_STILL_OPEN；檔案、索引、Run／Dispatch 紀錄、workflow log 與 tmux 呼叫均不變 |

等價分割：乾淨、未暫存修改、已暫存修改、未追蹤檔案，以及混合狀態；對乾淨 worktree 再依分支是否包含未合併提交分割。只取各組代表情境，不宣稱已驗證每個檔案型態。

邊界值：以 **0／1 個有修改的檔案** 檢查可移除與必須保留的界線（TC-S3-01 至 TC-S3-05）；以 **0／1 個 main 尚未包含的提交** 檢查 branch 可刪除與必須保留的界線（TC-S3-05、TC-S3-06）。這是最小輸入與相鄰狀態的檢查，不代表多檔案或大量提交的效能測試。open／closed 是生命週期分割，另外以 TC-S3-07 與關閉後 clean 案例驗證，不當作數值上下界。

判定同時檢查 CLI 回應、實際檔案位元組、Git 索引內容、staged／unstaged diff、worktree 註冊、branch 指向與可讀取的提交；保留時不應出現該 member 的 worktree_removed 事件。settled 結果與 report 也不應因 release／clean 改變。這能避免只檢查指令沒報錯或目錄還在，卻漏掉內容已被改動的情形。

## 自動化重現與證據

```sh
cargo test --locked --test agent_lifecycle_cleanup -- --nocapture
```

測試程式：[agent_lifecycle_cleanup.rs](../tests/agent_lifecycle_cleanup.rs)。本批由 AI 設計、撰寫及執行；不計入使用者人工操作數量。本次結果為 **7 passed、0 failed、0 ignored**。完整套件為 **216 passed、4 failed、0 ignored**，失敗仍為先前的 TC-AL-01 至 TC-AL-04；build、Clippy、文件及授權標頭檢查通過。

證據：[七項測試日誌](../test-results/agent-lifecycle-cleanup-ai.log)、[本次完整套件日誌](../test-results/agent-lifecycle-full-suite-2026-12-28-ai.log)、[指令、結果與來源雜湊](../test-results/agent-lifecycle-cleanup-verification-ai.json)。先前紀錄為 209 通過、4 失敗；本次新增 7 個通過案例，四項問題仍未修復。這個測試數量比較不等於程式碼覆蓋率。

使用者於 2026-12-28 回覆「all pass」，依前一步指定範圍記錄為本人執行七項自動化案例並回報全部通過。尚未取得該次原始終端日誌，故未核對 exit code、耗時或來源版本；不算完成下方逐步人工 CLI 驗收。[使用者回報紀錄](../test-results/agent-lifecycle-cleanup-user-report.json)與 AI 執行日誌分開保存。

## 可由本人操作的補充驗收（核心操作及本人驗收判定已完成）

2026-12-28，使用者已親自完成 MAN-S3-01：啟動 fresh keeper、修改 README.md、新增未追蹤的 draft.txt、結算、release --remove-worktree、finish 與 run clean。五次 CLI 指令 exit code 均為 0；三個清理階段 keeper 均回報 removed=false，兩檔 SHA-256 與修改／未追蹤狀態維持不變。AI 核對原始日誌後判定本情境的成果保護驗收通過。使用者判定原文為「符合原先的預期」；原因解說由 AI 提供，未另取得本人因果說明。這是一項混合情境的人工操作，不等同於七項自動化案例均已逐項人工驗收。

最後貼出的狀態少了一行 ?? draft.txt；AI 查核保存的 s3-after-clean-status.log 與目前 Git 狀態，兩者皆仍有該行，並確認 draft.txt 尚未追蹤。另由 AI 唯讀核對儲存紀錄，先前的 Succeeded、報告與 released_at 仍存在；使用者尚未提供下方 dispatch show 的 CLI 操作紀錄。

證據：[核對與判定](../test-results/manual-s3-01/observation.json)、[release](../test-results/manual-s3-01/s3-release.log)、[finish](../test-results/manual-s3-01/s3-finish.log)、[clean](../test-results/manual-s3-01/s3-clean.log)、[最終內容查核](../test-results/manual-s3-01/s3-after-clean-check.log)、[最終 Git 狀態](../test-results/manual-s3-01/s3-after-clean-status.log)。原始日誌保留於臨時 lab；公開副本替換絕對路徑，去識別化的 sha256 檔僅供核對，不能直接執行。

此流程重用既有 setup 工具，只建立新的臨時 lab。參數 3 指準備案例環境；本次不注入 tmux 失敗，也不延續之前的 lab。這是成果保護的補充驗收，不新增為先前四項故障的人工作業紀錄。

1. 執行 `cargo run --locked --example agent_lifecycle_manual -- 3`，source 工具這次印出的 env.sh。確認環境中的 cargo 可用，保留 terminal 輸出。準備環境本身不算完成測試。
2. 執行下列命令啟動 fresh member，確認 launch exit=0 後再讀取 JSON：

```sh
oatlab role fire fresh --name keeper --prompt 'prepare a draft' \
  > "$OAT_LIFECYCLE_LAB/s3-member.json" \
  2> "$OAT_LIFECYCLE_LAB/s3-member.stderr"
printf 'launch exit=%s\n' "$?"
export OAT_DISPATCH_ID="$(python3 -c 'import json, os; from pathlib import Path; print(json.loads((Path(os.environ["OAT_LIFECYCLE_LAB"]) / "s3-member.json").read_text())["dispatch_id"])')"
export OAT_S3_WORKTREE="$(python3 -c 'import json, os; from pathlib import Path; print(json.loads((Path(os.environ["OAT_LIFECYCLE_LAB"]) / "s3-member.json").read_text())["worktree"])')"
printf 'worktree=%s\n' "$OAT_S3_WORKTREE"
```

3. 確認這個 worktree 位於本次臨時 lab。自行選擇並記錄兩段文字，將一段加入此 worktree 的 README.md（不要 git add），另一段存成 draft.txt（不要 git add）。不要改主專案中的檔案。先檢視 diff 與狀態，再保存內容雜湊：

```sh
git -C "$OAT_S3_WORKTREE" status --porcelain | tee "$OAT_LIFECYCLE_LAB/s3-before-status.log"
git -C "$OAT_S3_WORKTREE" diff -- README.md | tee "$OAT_LIFECYCLE_LAB/s3-before-diff.log"
sha256sum "$OAT_S3_WORKTREE/README.md" "$OAT_S3_WORKTREE/draft.txt" \
  > "$OAT_LIFECYCLE_LAB/s3-before.sha256"
```

4. 先回報工作結果，再釋放 member。每次命令後立即保存 exit code，並檢視 release JSON：

```sh
oatlab dispatch done --outcome succeeded --report 'draft available for review' \
  > "$OAT_LIFECYCLE_LAB/s3-done.log" 2>&1
printf 'done exit=%s\n' "$?"
oatlab dispatch release --remove-worktree \
  > "$OAT_LIFECYCLE_LAB/s3-release.log" 2>&1
printf 'release exit=%s\n' "$?"
cat "$OAT_LIFECYCLE_LAB/s3-release.log"
sha256sum -c "$OAT_LIFECYCLE_LAB/s3-before.sha256"
```

預期 release 成功、worktree.removed=false 且有 kept_reason，兩個檔案的內容查核皆為 OK。再執行 `git status --porcelain`，確認修改與未追蹤狀態仍存在。release 成功與 worktree 被保留可以同時成立；不代表清理指令失敗。

5. 執行 `oatlab meta finish` 並保存輸出與 exit code，再執行 `oatlab run clean` 並保存輸出與 exit code。兩份回應都應指出這個 member worktree 被保留。再次執行相同的 sha256sum 查核並閱讀檔案；最後查詢 `oatlab dispatch show`，確認先前報告與成功結算仍可取得。不要使用 --force 來讓測試通過。
6. 由本人記錄：選了哪些內容、實際結果、是否符合預期、release 與移除 worktree 有何差別，以及本測試仍不能證明哪些情境安全。日誌保存並核對後，才標記這次人工驗收完成。

## 限制

這批使用真實 Git／檔案系統及 CLI execute 入口，未驗證 OS 程序 exit code 或真實模型／tmux session。session shutdown 僅查核 stub 收到指定 session 的 kill-session 呼叫。未涵蓋 ignored files、submodule、符號連結、磁碟寫入失敗、並行清理、強制清理、所有角色與平台；也不能代替啟動失敗回滾的 TC-AL-03。七個案例通過不代表整個產品已無缺陷，程式碼覆蓋率仍需另外量測。
