# Handy Reader M4 脱敏验证报告

本报告只记录 M4 讨论找回、隐私清理与版本收口。不改 `docs/m1-verification-report.md`、`docs/m2-verification-report.md`、`docs/m3-verification-report.md`、`docs/m3-followup-verification-report.md`。

## 1. 被测提交

| 项               | 值                                         |
| ---------------- | ------------------------------------------ |
| 基线分支         | `cursor/handy-fork-item104-start-r1-d8b7`  |
| 基线提交         | `989602dff653c91af285aa50a09b40503efc3dc7` |
| 本分支           | `cursor/handy-fork-item105-start-r1-3c7a`  |
| 最终被测产品提交 | `efcb31aeeb3a161c95eaa1ef0be12e4df4bcec35` |
| 本报告           | 仅新增本文件。产品提交与本报告提交分开标识 |

启动时已核对：本地与远端基线分支 HEAD 均为 `989602dff653c91af285aa50a09b40503efc3dc7`，且包含 M3 补证修复与 `docs/m3-followup-verification-report.md`。复跑环境为云端 macOS。只用合成选文、合成口述、临时草稿目录和模拟失败路径，未使用真实账号、凭据、私人选文、剪贴板或个人录音。

## 2. 全部门禁

均在最终被测产品提交 `efcb31aeeb3a161c95eaa1ef0be12e4df4bcec35` 上执行。未关闭校验，未用跳过替代通过。

| #   | 实际命令                                                                  | 退出码    | 通过 / 失败 / 忽略             | 简短结果                                                                                                                                |
| --- | ------------------------------------------------------------------------- | --------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `cargo test`（`src-tauri`）                                               | 0         | 489 / 0 / 20                   | lib 单测 489 通过、20 忽略。忽略项为基线既有忽略。main 与 doc-tests 为 0                                                                |
| 1b  | `cargo test reader::`                                                     | 0         | 134 / 0 / 0                    | Reader 专项 134 条全部通过，含 M1–M3 回归                                                                                               |
| 1c  | `cargo test reader::recover`                                              | 0         | 17 / 0 / 0                     | M4 找回、过期、墓碑、容量与迁移专项全部通过                                                                                             |
| 2   | `bun run test:frontend`                                                   | 0         | 5 个脚本通过 / 0 失败 / 0 跳过 | keyboard、readerLogic、recoverLogic、portableInstaller、clipboard 均打印全部断言通过。clipboard 失败路径会打印预期错误，脚本仍以 0 退出 |
| 3   | `bunx tsc --noEmit`                                                       | 0         | 类型检查通过                   | 无类型错误                                                                                                                              |
| 4   | `bun run build`                                                           | 0         | 前端生产构建通过               | 产出主窗口与 Reader 卡片资源                                                                                                            |
| 5   | `bun run check:translations`                                              | 0         | 29 份语言文件 key 齐全         | 参考语言 717 个 key                                                                                                                     |
| 6   | `cargo check`（`src-tauri`）                                              | 0         | 编译通过                       | 无 error                                                                                                                                |
| 7   | `cargo clippy`（`src-tauri`）                                             | 0         | 通过                           | 无 error。仍有基线既有 warning（`clipboard.rs`、`managers/model.rs`）                                                                   |
| 8   | `cargo fmt -- --check`；`bunx prettier --check .`；`bun run format:check` | 0 / 0 / 0 | 格式通过                       | Rust 与前端格式检查均通过                                                                                                               |

本次没有因缺少依赖而失败或无法执行的门禁。

## 3. 关键正反例

以下均为合成数据单测，不代表真机操作已通过。合成选文为「合成选文：河流为何改道。」或同结构短句，合成补充为「请区分事实和推测。」一类口述。

### 收录与列表

| 用例                                               | 结果                                                             |
| -------------------------------------------------- | ---------------------------------------------------------------- |
| 只看过首答、无补充、无候选稿，不得入列             | 通过 `first_answer_without_supplement_or_candidate_is_excluded`  |
| 转写文字、待重试音频片段、未确认候选稿均可入列     | 通过 `spoken_supplement_retry_fragment_and_candidate_are_listed` |
| 同轮更新不重复，多轮按最近更新倒序                 | 通过 `same_round_updates_do_not_duplicate_and_sort_newest_first` |
| 无记录时入口隐藏；默认折叠最多一行，展开后倒序     | 通过 `recoverLogic.test.ts`                                      |
| 普通听写保留 5 条时，草稿库仍可保留 6 条且目录分离 | 通过 `dictation_history_limit_does_not_share_draft_storage`      |

### 安全恢复

| 用例                                      | 结果                                                                           |
| ----------------------------------------- | ------------------------------------------------------------------------------ |
| 恢复后开麦 / 外发 / 复制 / 粘贴计数均为 0 | 通过 `restore_counts_zero_mic_request_copy_and_paste`                          |
| 已有及新生成候选稿均不能采用，只能复制    | 同上，且 `restored_round_is_copy_only_and_cannot_adopt`、`readerLogic.test.ts` |
| 相同文字选区不能当作原目标                | 通过 `restore_does_not_treat_same_text_as_original_target`                     |
| 明确继续口述才会再次开麦                  | 恢复用例在计数仍为 0 之后，才调用 `begin_follow_up`                            |

恢复命令在 Reader 正在收音或听写占用麦克风时直接拒绝，避免抢走正在进行的录音。写回路径在恢复后底层拒绝旧目标。

### 完成、过期与迟到任务

| 用例                                           | 结果                                                                                           |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| 查看、恢复、重启、迁移、迟到回调不刷新 24 小时 | 通过 `view_restore_restart_and_late_callback_do_not_refresh_ttl`                               |
| 满 24 小时失效，并清掉关联音频                 | 通过 `ttl_boundary_expires_at_exactly_24h_and_clears_audio`：23:59:59.999 仍在，满 24 小时消失 |
| 先删后回调，不复活、不留音频，其他轮次保留     | 通过 `delete_then_late_callback_cannot_revive_or_leave_audio`                                  |
| 先回调后删，重启后不复活                       | 通过 `callback_then_delete_still_clears_and_restart_does_not_revive`                           |
| 写回未确认仍可找回                             | 通过 `unconfirmed_write_stays_recoverable`                                                     |

采用成功、主动删除或到期后，列表立即去掉该轮，草稿正文、元数据和关联临时音频一并清除，只留不含选文和口述的墓碑。

### 容量、迁移与降级

| 用例                                                        | 结果                                                              |
| ----------------------------------------------------------- | ----------------------------------------------------------------- |
| 草稿超过条数上限时按最旧优先淘汰，并清音频                  | 通过 `draft_count_limit_evicts_oldest_and_clears_its_audio`       |
| 草稿体积计入关联 WAV                                        | 通过 `draft_byte_budget_counts_associated_audio`                  |
| 墓碑被淘汰后，旧世代任务仍不能复活                          | 通过 `tombstone_eviction_still_blocks_old_generation_revival`     |
| M3 单草稿只导入一次；删除后重复启动不重新导入；损坏档不阻塞 | 通过 `m3_single_draft_migrates_once_and_skips_expired_or_corrupt` |
| 缺失音频时保留可读转写，并降为待重试请求                    | 通过 `missing_audio_degrades_without_dropping_readable_text`      |

## 4. 容量上限

| 项             | 数值   | 理由                                                                                              |
| -------------- | ------ | ------------------------------------------------------------------------------------------------- |
| 草稿条数上限   | 20     | 24 小时内可能并存多轮未完成讨论，20 条够用，又不会无限堆积                                        |
| 草稿总字节上限 | 64 MiB | 长录没有固定时长上限。16 kHz 单声道 WAV 大约每分钟数 MiB，64 MiB 能留下若干长段，同时避免占满磁盘 |
| 墓碑条数上限   | 64     | 墓碑不含正文，条数高于草稿，便于挡住一批完成后的迟到回调                                          |
| 墓碑总字节上限 | 64 KiB | 墓碑只有编号、世代、关闭时间和原因，64 KiB 足够放下上限条数                                       |

音频计入方式：每轮 `audio/{id}.wav` 的实际文件字节，加上该轮 JSON 记录字节，一并计入草稿库总字节。墓碑库只计墓碑 JSON 字节，不含音频。任一库超限时，按更新时间或关闭时间从最旧开始淘汰；同一时间再按 id 稳定排序。淘汰草稿时同步删除该轮音频。

## 5. 语言与版本

| 项           | 结果                                                                                                                                                                              |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| zh           | `reader.recoverTitle` 为「继续刚才的讨论」。恢复、仅可复制、删除、卡片状态、失败与重试、麦克风与剪贴板占用均为中文，无英文残留                                                    |
| zh-TW        | 已补齐 M1–M4 Reader 文案。`reader.recoverTitle` 为「繼續剛才的討論」。与英文逐 key 对照，除产品名 `Handy Reader` 外无整句照抄                                                     |
| en           | `Continue the last discussion` 及对应恢复、删除、状态、仅可复制提示齐全                                                                                                           |
| 29 语种      | `check:translations` 通过，参考语言 717 个 key，键集合一致                                                                                                                        |
| Handy Reader | 仅改 `src-tauri/tauri.reader.conf.json`：`productName` 仍为 `Handy Reader`，`identifier` 仍为 `com.handy.reader`，新增生效版本 `0.10.3-reader.0.2`                                |
| 原版 Handy   | 相对基线，`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml` 无 diff。产品名仍为 `Handy`，Bundle ID 仍为 `com.pais.handy`，版本仍为 `0.10.3`。`package.json` 版本仍为 `0.10.3` |

两款应用继续按不同产品名和 Bundle ID 独立共存。

## 6. 遗留告警

- `cargo clippy` 退出码 0，但仍打印基线既有 warning。
- 依赖 `block v0.1.6` 仍有 future-incompat 提示。
- `cargo test` 忽略 20 条，均为基线既有忽略。
- 前端生产构建仍提示部分 chunk 大于 500 kB，与本次改动无关。

这些都没有让门禁失败。

## 7. macOS 真机未测项

以下项目本次仍未做真机操作验证，不能用单测结果代替：

1. 真机历史页在有/无讨论时，「继续刚才的讨论」显示、折叠一行与展开倒序
2. 真机从历史页恢复到非抢焦浮窗，确认不开麦、不外发、不自动复制或写回
3. 真机恢复后仅复制候选稿，以及 Ctrl+Option 继续口述
4. 真机删除单条、最后一条消失后入口不留空位
5. 真机满 24 小时后的列表消失与重启后再看
6. 真机采用成功、写回未确认、复制后的列表去留
7. 真机恢复时正在录音不被抢走
8. 真机与原版 Handy 共存，以及系统权限项可区分
9. 真机安装后的 Handy Reader 版本号显示为 `0.10.3-reader.0.2`
