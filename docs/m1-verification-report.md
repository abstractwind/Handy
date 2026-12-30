# Handy Reader M1 脱敏验证报告

## 1. 被测提交

| 项           | 值                                          |
| ------------ | ------------------------------------------- |
| 基线 `main`  | `c977272f0962774d7372cedcfd30790703ff1107`  |
| 被测基础提交 | `fbbdede9199a363dc3031e3609212623e7a4485d`  |
| 分支         | `cursor/handy-fork-item102-start-r1-b523`   |
| 代码修复     | 无。复跑时工作区干净，HEAD 即上述基础提交。 |
| 本报告       | 仅新增本文件，不改功能代码。                |

复跑环境：云端 macOS，Rust 工具链可用，Bun 可用。未使用真实账号、凭据、录音、选文或剪贴板内容。

## 2. 六项门禁

均在 `fbbdede9199a363dc3031e3609212623e7a4485d` 上执行。

| #   | 实际命令                                                                  | 退出码    | 通过 / 失败 / 跳过             | 简短结果                                                                                                                                                                    |
| --- | ------------------------------------------------------------------------- | --------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `cargo check`（`src-tauri`）                                              | 0         | 编译通过                       | 无 error。存在依赖侧 future-incompat 提示，不影响本次结果。                                                                                                                 |
| 2   | `cargo test`（`src-tauri`）                                               | 0         | 383 / 0 / 20                   | lib 单测 383 通过、20 忽略；main 与 doc-test 为 0。忽略项为基线既有忽略，不是本次跳过。                                                                                     |
| 2b  | `cargo test reader:: -- --nocapture`                                      | 0         | 28 / 0 / 0                     | Reader 专项 28 条全部通过。                                                                                                                                                 |
| 3   | `cargo clippy`（`src-tauri`）                                             | 0         | 通过                           | 无 error。仍有基线既有 warning（如 `clipboard.rs`、`managers/model.rs`），未当作失败。                                                                                      |
| 4   | `bunx tsc --noEmit`                                                       | 0         | 类型检查通过                   | 无类型错误。                                                                                                                                                                |
| 5   | `bun run test:frontend`                                                   | 0         | 4 个脚本通过 / 0 失败 / 0 跳过 | 仓库无 Jest 计数器。四个脚本均打印全部断言通过。断言合计：keyboard 14、readerLogic 6、portableInstaller 6、clipboard 2。clipboard 失败路径会打印预期错误，脚本仍以 0 退出。 |
| 6   | `cargo fmt -- --check`；`bunx prettier --check .`；`bun run format:check` | 0 / 0 / 0 | 格式通过                       | Rust 与前端格式检查均通过。                                                                                                                                                 |

补充：`bun run check:translations` 退出码 0，29 份语言文件 key 齐全。

本次没有因缺少依赖而失败或无法执行的门禁。

## 3. 关键 M1 用例

以下均为合成数据单测，不代表真机操作已通过。

### 选区判定

| 用例                   | 结果                                                     |
| ---------------------- | -------------------------------------------------------- |
| 正常非空选区接受       | 通过 `accepts_a_normal_non_blank_selection`              |
| 无选区拒绝             | 通过 `rejects_missing_selection_without_calling_a_model` |
| 空白选区拒绝           | 通过 `rejects_whitespace_only_selection`                 |
| 不可读 / 未授权拒绝    | 通过 `rejects_unreadable_or_untrusted_targets`           |
| 密码或敏感区拒绝       | 通过 `rejects_password_and_secure_fields`                |
| 敏感优先于不可读       | 通过 `sensitive_check_wins_over_unreadable`              |
| 放弃选区不进入模型请求 | 通过 `abandoned_selection_never_becomes_a_model_request` |

未覆盖：真机 AX 读取、真实密码框、真实不可读控件。

### 录音互斥

| 用例                         | 结果                                                                       |
| ---------------------------- | -------------------------------------------------------------------------- |
| 听写先录，追问被拒且不排队   | 通过 `dictation_first_blocks_reader_without_queueing`                      |
| 追问先录，听写被拒且不抢麦   | 通过 `reader_first_blocks_dictation_without_stealing`                      |
| 取消或失败后可再次开始       | 通过 `cancel_or_failure_releases_the_mic_for_the_next_turn`                |
| 卡片可见但不占麦时仍允许直填 | 通过 `visible_card_does_not_block_direct_fill_unless_reader_holds_the_mic` |

未覆盖：真机 Fn / Ctrl+Fn / Ctrl+Option 并发、真实麦克风占用提示。

### 卡片与轮次防串写

| 用例                           | 结果                                                        |
| ------------------------------ | ----------------------------------------------------------- |
| 旧回复不能覆盖新一轮           | 通过 `stale_reply_cannot_overwrite_a_newer_round`           |
| 收起后在途请求作废             | 通过 `dismiss_invalidates_in_flight_requests`               |
| 追问提升 request，不丢本轮选文 | 通过 `follow_up_bumps_request_without_losing_the_selection` |
| 过期 token 不能写回            | 通过 `writeback_cannot_run_on_a_stale_token`                |
| 前端丢弃过期卡片事件           | 通过 `readerLogic.test.ts`                                  |

未覆盖：真机 Esc / 点击外部收起、非焦点窗口行为。

### 写回核验

| 用例                         | 结果                                                                 |
| ---------------------------- | -------------------------------------------------------------------- |
| 正常替换并保留前后文         | 通过 `normal_replace_keeps_surrounding_text`                         |
| 目标漂移拒绝且不粘贴         | 通过 `drifted_target_is_refused_without_pasting`                     |
| 相同文字不同位置可区分       | 通过 `identical_text_at_different_offsets_is_not_the_same_selection` |
| 忽略粘贴只尝试一次且不报成功 | 通过 `ignored_paste_is_unconfirmed_and_never_retried`                |
| 剪贴板无法安全备份则拒绝     | 通过 `unsafe_clipboard_backup_refuses_paste`                         |
| 目标不可写拒绝               | 通过 `unwritable_target_is_refused`                                  |
| 中途新复制优先保留           | 通过 `clipboard_restore_yields_to_a_newer_user_copy`                 |

未覆盖：真机标准粘贴、回读确认、一次原生撤销、网页忽略粘贴。

### 其他 M1 逻辑

| 用例                                | 结果 |
| ----------------------------------- | ---- |
| Reader identifier 与原版 Handy 区分 | 通过 |
| Reader 默认快捷键不与原版默认重叠   | 通过 |
| 未明确要求时不提供候选稿            | 通过 |
| 明确要求替换文本才允许候选稿        | 通过 |

## 4. 29 份语言资源

相对基线，29 个 `src/i18n/locales/*/translation.json` 均只新增同一组 key，未删除、未改既有译文。每文件 diff 为 +17 / -1，其中 -1 是给原最后一项补逗号。

涉及语言：`ar` `bg` `ca` `cs` `da` `de` `en` `es` `fr` `he` `hi` `hu` `hy` `id` `it` `ja` `ko` `ne` `nl` `pl` `pt` `ru` `sv` `th` `tr` `uk` `vi` `zh` `zh-TW`。

| Key                          | 用途                                              | M1 必要性                    |
| ---------------------------- | ------------------------------------------------- | ---------------------------- |
| `errors.microphoneBusyTitle` | 听写侧麦克风占用标题；托盘 / notice 需要 `*Title` | 必要。后触发一方要提示占用。 |
| `errors.microphoneBusy`      | 麦克风占用说明                                    | 必要。                       |
| `reader.title`               | 轻卡标题                                          | 必要。                       |
| `reader.reading`             | 正在读取选文                                      | 必要。                       |
| `reader.waiting`             | 等待后处理模型                                    | 必要。                       |
| `reader.recording`           | 追问录音中                                        | 必要。                       |
| `reader.occupied`            | 追问侧占用提示                                    | 必要。                       |
| `reader.unconfirmed`         | 写回未确认                                        | 必要。                       |
| `reader.written`             | 已写入                                            | 必要。                       |
| `reader.adopt`               | 「采用」按钮                                      | 必要。                       |
| `reader.copy`                | 「复制」按钮                                      | 必要。                       |
| `reader.noModel`             | 未配置后处理模型                                  | 必要。                       |
| `reader.modelFailed`         | 模型无回复                                        | 必要。                       |
| `reader.emptySpeech`         | 追问无语音                                        | 必要。                       |

结论：

- 上述 key 均为 M1 卡片、占用提示、采用/复制、写回结果所需文案。
- 29 份文件都补了这些 key，是因为仓库 `check:translations` 要求各语言 key 齐全，否则门禁失败。
- `en`、`zh` 写了对应语言文案。其余 27 份目前是英文占位，只保证 key 存在。
- 这不属于第四棒「全面多语言收口」。没有改设置页、历史、引导等既有文案，也没有做全面翻译校对。

## 5. 云端未测的 macOS 真机项

以下项目本次未做真机操作验证：

1. 与原版 Handy 共存，以及 Fn / Ctrl+Fn / Ctrl+Option 热键不互抢、不重复触发
2. 系统权限项可区分，以及辅助功能选区读取（含无选区、空白、不可读、密码或敏感区）
3. 轻卡位置、非焦点、不改变原文
4. 语音追问、本地转写、不外传音频
5. 浏览器或其他前台应用中的替换、回读确认、一次原生撤销
6. 剪贴板备份、归属检查、中途新复制优先保留

这些只能在真机手测，不能用本次单测结果代替。
