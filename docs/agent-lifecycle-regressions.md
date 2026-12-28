# Agent Lifecycle：四個回歸情境與人工重現

建立日期：2026 年 12 月 6 日。追蹤：[Issue #9](https://github.com/killelder/oat-agents/issues/9)。

受測程式基準為 `cb9bab181657c3132691ec24069dc18c4fc6b869`；本工作分支新增測試與文件，未修改產品程式。使用者選定以下四個情境，AI 協助實作與初次自動化驗證。四項人工 CLI 操作與使用者本人影響分析均已收到；AI 已核對並保存證據。使用者原始推測與證據支持的結論分開記錄，收到分析不代表影響假設已獲驗證。

> 更新（2026-12-28，PR #28 協作修改）：四項已知問題測試 TC-AL-01～04 已標記為 `#[ignore = "bug: ..."]`，追蹤於 [#29](https://github.com/killelder/oat-agents/issues/29)（TC-AL-01、02，可能同一根因）、[#5](https://github.com/killelder/oat-agents/issues/5)（TC-AL-03）、[#30](https://github.com/killelder/oat-agents/issues/30)（TC-AL-04）；測試本體與斷言未改，問題尚未修復。本分支的預設套件因此為 216 通過、0 失敗、4 ignored；加上 `-- --ignored` 仍會重現四項失敗（exit=101）。本文其他段落的「216 通過、4 失敗」是標記前的原始執行紀錄，予以保留。

## 驗收準則與目前結果

| ID | 使用者指定情境 | 本次驗收準則 | AI 自動化實際觀察 |
| --- | --- | --- | --- |
| TC-AL-01 | Run 關閉後啟動沒有並行限制的角色 | 拒絕請求，指出 Run 已關閉，不建立 Dispatch、不呼叫 new-session | Run 仍關閉，但請求成功；新增 1 個 Dispatch 與 1 次 new-session 呼叫 |
| TC-AL-02 | Run 關閉後仍接受派送，工作卡在佇列 | 即使角色有空位，也應拒絕，不新增等待項目 | limited 的 active=0，仍回傳 queued=true；等待數量為 1，執行一次 run wait 後仍為 1 |
| TC-AL-03 | tmux 啟動失敗後殘留 worktree 與 branch | 清除該次新建的 worktree／branch，且相同名稱可以重試 | new-session 回傳故障；worktree、Git 註冊與 branch 均殘留，無 Dispatch 記錄，相同名稱重試失敗 |
| TC-AL-04 | 完成通知寫入失敗後無法重送報告 | 修復 inbox 儲存後，同一報告可以成功完成一次通知，狀態與事件一致 | 第一次 internal_error，但已 settled；修復後重試為 already_settled；通知 0 筆、結算事件 0 筆 |

測試以可復原性及上述驗收準則為斷言。前兩項有明確的關閉語意依據：meta finish 實作註解指出 closed Run 不再啟動工作，ADR-0006 說明關閉時丟棄等待工作。第三、四項是本次要求的故障復原準則，修正方式仍需維護者評估。

四個情境均在本次自動化中重現；這不表示有四個獨立根因。前兩項很可能共享 role fire 入口缺少關閉檢查的根因。角色啟動是否真的產生模型工作不在本次證據範圍內：tmux 為 recording stub，只有 Git 與檔案系統操作是真實執行。

## 自動化案例與證據

實作：[agent_lifecycle_regressions.rs](../tests/agent_lifecycle_regressions.rs)。執行：

```sh
(
  set -o pipefail
  mkdir -p test-results
  cargo test --locked --test agent_lifecycle_regressions \
    -- --ignored --nocapture --test-threads=1 2>&1 |
    tee test-results/agent-lifecycle-regressions-user.log
)
```

本次 AI 執行結果為 `0 passed; 4 failed; 0 ignored; 0 measured; 0 filtered out`，耗時 0.77s，Cargo exit code 為 101。AI 的[去識別化執行日誌](../test-results/agent-lifecycle-regressions-ai.log)與使用者日誌分開保存。失敗斷言代表實際行為不符合驗收準則；修正產品後，這四個案例應通過。

AI 第一次準備 TC-AL-02 時，正向控制的 member 尚未釋放，占用 1 個名額；已修正為先 done、release，再 finish，並確認 active=0 後重跑。表格採用修正前置條件後的結果。

### 整體檢查與 CLI 工具驗證

- AI 完整套件 `cargo test --locked --no-fail-fast`：209 passed、4 failed、0 ignored；只有上述四個新回歸案例失敗，lifecycle 16 個案例全部通過。[完整去識別化日誌](../test-results/agent-lifecycle-full-suite-ai.log)。
- `cargo build --locked --all-targets` 與 `cargo clippy --locked --all-targets -- -D warnings` 均通過。
- AI 已用準備工具建立四個臨時 lab，透過正式 binary 檢查四組重現操作與 exit code，結果與自動化一致。[CLI 檢查摘要](../test-results/agent-lifecycle-cli-smoke-ai.json)。此為操作指南可用性的 AI 驗證，未計為使用者人工執行。
- [驗證資訊](../test-results/agent-lifecycle-verification-ai.json)記錄日期、操作者、基準、指令及測試來源 SHA-256。去識別化日誌替換絕對專案路徑與 Cargo target 路徑；部分公開副本另移除末尾多餘空白行，見 [格式處理紀錄](../test-results/evidence-formatting.json)，原始版本保留於本機 /tmp。

## 測試設計

| 案例 | 方法 | 重要控制與限制 |
| --- | --- | --- |
| TC-AL-01 | Run 狀態轉移；不限流路徑 | 同一角色在關閉前可正常啟動；使用 existing role 與主 worktree，避免 meta worktree 被清理造成另一種錯誤 |
| TC-AL-02 | Run 狀態轉移；有限流路徑 | max_concurrent=1，正向控制先完成與釋放，關閉後 active=0；驗證排隊並非因容量已滿 |
| TC-AL-03 | tmux 故障注入；資源清理與重試 | list-sessions 可執行，只讓 new-session 回傳 23；檢查檔案路徑、Git 註冊及 branch，再恢復正常 stub 並重試同名工作 |
| TC-AL-04 | 儲存故障注入；跨檔案狀態一致性與重試 | 空 inbox 暫存後以檔案阻擋原目錄位置，避免 chmod 在 root 下失效；先恢復原目錄，再用相同 Dispatch 與報告重試 |

不限流／有限流是角色設定的等價分組。open／closed 是 Run 狀態分組。這些屬於狀態與路徑測試；本文件不將它們宣稱為數值上下界測試，也不以這四例推算整體程式碼覆蓋率。

可能根因的原始碼位置：

- [role fire](../src/commands/role.rs)：不限流直接 launch；有限流先 push，再由 drain_with 檢查 closed。
- [launch_dispatch](../src/launch/mod.rs)：tmux start_session 失敗時直接返回；此路徑缺少 fresh worktree 的復原。
- [dispatch done](../src/commands/dispatch.rs)：先 save_dispatch，再 append_inbox；通知失敗後，重試先遇到 is_settled 的拒絕分支。

## 人工重現準備

準備工具：[agent_lifecycle_manual.rs](../examples/agent_lifecycle_manual.rs)。它只建立臨時 Git repository、fixture plugin、隔離的測試 home／信任資料、Run 與模擬 tmux，並產生 env.sh。它不判定人工測試結果。後續 oatlab 函式呼叫正式 oat-agents binary，由使用者自行執行與判讀。

每個案例都重新準備一個 lab。在專案目錄執行，末尾數字換成案例編號 1、2、3、4：

```sh
cargo run --locked --example agent_lifecycle_manual -- 1
```

接著執行輸出中的 `source '/tmp/oat-lifecycle-manual-.../env.sh'` 那一行。臨時目錄位置每次不同，不要直接使用文件中的省略範例。source 後，這個終端的 oatlab 命令與 OAT_* 變數會指向該 lab。

如需終端逐字紀錄，可以在準備前執行 `script -q test-results/manual-al-01.typescript`，完成該次人工操作後輸入 `exit` 結束紀錄。分享前檢查並去識別化終端紀錄；原始版本留存本機。

### 人工 TC-AL-01：關閉後派送不限流角色

使用新準備的案例 1 lab：

```sh
oatlab meta finish
cat "$OAT_AGENTS_STATE_DIR/runs/$OAT_RUN_ID/run.json"
oatlab role fire unlimited --from "$OAT_LIFECYCLE_REPO" \
  --name late --prompt inspect
oat_cli_exit=$?
printf 'role fire exit=%s\n' "$oat_cli_exit"
oatlab log show --run "$OAT_RUN_ID" --format json
```

自行檢查：finish 的 closed_at 是否存在？role fire 回傳錯誤還是成功？關閉後是否又出現 unlimited 的 agent_enter？預期應拒絕；若得到成功 JSON 與新 Dispatch，保存該輸出作為不符合預期的證據。

### 人工 TC-AL-02：關閉後仍入列

使用新準備的案例 2 lab：

```sh
oatlab meta finish
oatlab role fire limited --from "$OAT_LIFECYCLE_REPO" \
  --name late --prompt inspect
oat_cli_exit=$?
printf 'role fire exit=%s\n' "$oat_cli_exit"
python3 -c 'import os,pathlib; p=pathlib.Path(os.environ["OAT_AGENTS_STATE_DIR"])/"runs"/os.environ["OAT_RUN_ID"] /"queue"; print("waiting:",len(list(p.glob("*.json"))))'
oatlab run wait --timeout-ms 0
python3 -c 'import os,pathlib; p=pathlib.Path(os.environ["OAT_AGENTS_STATE_DIR"])/"runs"/os.environ["OAT_RUN_ID"] /"queue"; print("waiting after wait:",len(list(p.glob("*.json"))))'
```

自行檢查：回應是否包含 active=0、queued=true？等待前後是否仍有一筆？預期 closed Run 應直接拒絕，佇列保持空白。queued launch 尚不是 Dispatch，不應把等待項目稱為已啟動的 Dispatch。

### 人工 TC-AL-03：tmux 啟動失敗與同名重試

使用新準備的案例 3 lab：

```sh
export OAT_TMUX_COMMAND="$OAT_LIFECYCLE_LAB/fail-new-session.sh"
oatlab role fire fresh --name retryable --prompt work
oat_cli_exit=$?
printf 'failed launch exit=%s\n' "$oat_cli_exit"
git -C "$OAT_LIFECYCLE_REPO" worktree list
git -C "$OAT_LIFECYCLE_REPO" show-ref --verify refs/heads/oat/manual/retryable
export OAT_TMUX_COMMAND="$OAT_LIFECYCLE_LAB/fake-tmux.sh"
oatlab role fire fresh --name retryable --prompt work
oat_cli_exit=$?
printf 'retry exit=%s\n' "$oat_cli_exit"
```

自行檢查：第一次錯誤是否明確包含 injected_new_session_failure？Git 是否仍列出 repo.oat-manual-retryable 與對應 branch？恢復正常 stub 後同名重試是否成功？預期第一次失敗後無該次新建的 worktree／branch，且可重試。這裡沒有修改任何既有使用者工作。

### 人工 TC-AL-04：通知寫入失敗後重送

使用新準備的案例 4 lab：

```sh
oatlab role fire unlimited --from "$OAT_LIFECYCLE_REPO" \
  --name reporter --prompt inspect > "$OAT_LIFECYCLE_LAB/member.json"
cat "$OAT_LIFECYCLE_LAB/member.json"
export OAT_DISPATCH_ID="$(python3 -c 'import json,os,pathlib; print(json.loads((pathlib.Path(os.environ["OAT_LIFECYCLE_LAB"])/"member.json").read_text())["dispatch_id"])')"
oat_inbox="$OAT_AGENTS_STATE_DIR/runs/$OAT_RUN_ID/inbox"
mv "$oat_inbox" "$oat_inbox.saved"
printf '%s' 'injected inbox obstruction' > "$oat_inbox"
oatlab dispatch done --outcome succeeded --report 'manual report'
oat_cli_exit=$?
printf 'first done exit=%s\n' "$oat_cli_exit"
oatlab dispatch show
```

先保存第一次錯誤與查詢結果，然後修復本次刻意放入的阻擋檔案：

```sh
python3 - <<'REPAIR'
import os
from pathlib import Path
p = Path(os.environ['OAT_AGENTS_STATE_DIR']) / 'runs' / os.environ['OAT_RUN_ID'] / 'inbox'
assert p.is_file() and p.read_text() == 'injected inbox obstruction'
p.unlink()
p.with_name('inbox.saved').rename(p)
REPAIR
oatlab dispatch done --outcome succeeded --report 'manual report'
oat_cli_exit=$?
printf 'retry done exit=%s\n' "$oat_cli_exit"
oatlab run wait --ack --timeout-ms 0
oatlab log show --run "$OAT_RUN_ID" --format json
```

自行檢查：第一次是否報錯卻已顯示 Succeeded？修復後重試是否為 already_settled？run wait 是否沒有 member_done？預期修復後能成功完成一次通知與結算事件。一般的重複結算仍應拒絕；此處的問題是第一次回報只完成一部分。

## 人工紀錄表

四項操作均由使用者親自完成，使用者亦已提供四項影響分析；AI 核對原始日誌、狀態與通知紀錄，並另列證據限制。下表保留使用者原始看法，避免將待驗證的風險當作已發生的結果。

| 案例 | 操作者／日期 | 實際輸出與 exit code | 與預期是否一致 | 證據路徑 | 使用者分析 |
| --- | --- | --- | --- | --- | --- |
| TC-AL-01 | 使用者／2026-12-06 | finish 有 closed_at；同一 manual Run 的後續 role fire exit=0，新增 dispatch-87cf9d53；已核對儲存紀錄建立時間晚於關閉時間 | 不符合；使用者同意關閉後仍接受派送的解讀，判定 FAIL | [關閉日誌](../test-results/manual-al-01/01-finish.log)、[派送日誌](../test-results/manual-al-01/02-fire.log)、[核對紀錄](../test-results/manual-al-01/observation.json)；臨時 lab 路徑已去識別化 | 使用者：Run 明明已關閉，系統卻仍接受派送；可能有資源未回收。前者已有證據，後者保留為待驗證假設 |
| TC-AL-02 | 使用者／2026-12-28（台灣時間） | Run 已關閉，role fire exit=0、active=0、limit=1、queued=true；run wait 後同一 dispatch-99ef6927 仍等待，未啟動且無 Dispatch record | 不符合；AI 解讀為 FAIL | [關閉日誌](../test-results/manual-al-02/01-finish.log)、[派送日誌](../test-results/manual-al-02/02-fire.log)、[等待日誌](../test-results/manual-al-02/03-wait.log)、[核對紀錄](../test-results/manual-al-02/observation.json) | 使用者原文：「可能工作繼續跑，浪費資源」。AI 核對：目前觀察到 queued=true、active=0、未啟動且沒有 Dispatch record；可確認的是關閉後仍接受請求，工作留在佇列。工作持續執行及消耗運算資源的推測尚未驗證。 |
| TC-AL-03 | 使用者／2026-12-28（台灣時間） | 注入 new-session 失敗，exit=1；retryable worktree／branch 仍存在，branch 查詢 exit=0；恢復正常 stub 後同名重試仍因 branch 已存在而 exit=1 | 不符合；AI 解讀為 FAIL | [啟動失敗](../test-results/manual-al-03/01-failed-launch.log)、[worktree 清單](../test-results/manual-al-03/02-worktrees.log)、[branch 查詢](../test-results/manual-al-03/03-branch.log)、[重試](../test-results/manual-al-03/04-retry.log)、[核對紀錄](../test-results/manual-al-03/observation.json) | 使用者原文：「可能會有交付到錯誤的 brancj」。AI 核對：目前可確認啟動失敗後 worktree 與 branch 殘留，同名重試因 branch 已存在而失敗；未觀察到工作啟動或交付至錯誤分支。 |
| TC-AL-04 | 使用者／2026-12-28（台灣時間） | 初次 done exit=1、internal_error，但已 Succeeded 並保存報告；inbox 恢復後 retry exit=1、already_settled；inbox 為空，無 member_done 通知與該 member 的 agent_exit | 不符合；AI 解讀為 FAIL | [初次回報](../test-results/manual-al-04/02-first-done.log)、[失敗後狀態](../test-results/manual-al-04/03-after-failure.log)、[重送](../test-results/manual-al-04/04-retry-done.log)、[等待](../test-results/manual-al-04/05-wait.log)、[workflow](../test-results/manual-al-04/06-workflow.json)、[核對紀錄](../test-results/manual-al-04/observation.json) | 使用者原文：「可能會一直空等下去」。AI 核對：完成通知缺失且修復後重送遭拒，可能使依賴通知的 meta-agent 持續等待或流程無法推進。本次僅以 timeout-ms=0 查核，尚未實測長時間或無限等待。 |

TC-AL-01 的資源清理假設尚未確認：本次可直接證明的是關閉後接受新派送，且記錄新的 Dispatch；是否有關閉前的舊資源殘留，需另比對關閉前後的資源清單。TC-AL-03 檢查啟動失敗後的清理，不能直接代替這項假設的驗證。

TC-AL-02 的工作尚未啟動，不能據此宣稱它持續運算或浪費模型資源。使用 `--timeout-ms 0` 立即檢視所得的 timed_out=true 本身亦不代表長時間卡住。判定依據是已關閉 Run 仍接受派送，且角色尚有空位，同一等待項目在一次 run wait 後仍留在佇列。

TC-AL-03 的直接影響是資源殘留與同名重試受阻；「交付到錯誤分支」保留為使用者提出、尚未驗證的假設。

TC-AL-04 已查核原 inbox 目錄恢復且 backup 已移回；重送後仍無通知檔，workflow 也沒有對應 member_done 的收件事件及該 member 的 agent_exit。此處驗證的是部分寫入後的修復／重送能力，與正常完成後拒絕重複結算的 TC-R2-03 分開判讀。使用者提出可能持續空等的風險；本次未實測長時間等待，不宣稱已證明無限等待。

最後整理 Issue 或報告時，分別標明使用者選例／驗收準則、AI 自動化重現、使用者自行操作及分析。臨時 lab 會保留供查核；證據保存完成後再清理該次 lab。
