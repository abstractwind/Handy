# Handy Reader M2 脱敏验证报告

## 1. 被测提交

| 项           | 值                                                                |
| ------------ | ----------------------------------------------------------------- |
| 基线分支     | `cursor/handy-fork-item102-start-r1-b523`                         |
| 基线提交     | `632b1a3db856571553f6ee2e04ebbee9397db173`                        |
| 本分支       | `cursor/handy-fork-item103-start-r1-2631`                         |
| 被测产品提交 | `ead3e3d9edc6b9fa43b40e592e7e4d6bb6cd4ec8`                        |
| 本报告       | 仅新增本文件，不改功能代码，不改 `docs/m1-verification-report.md` |

启动时已核对：工作分支基于上述基线提交，HEAD 与基线一致。复跑环境为云端 macOS。未使用真实账号、凭据、录音、选文或剪贴板内容。合成数据只出现在单测里。

产品提交与本报告提交分开。门禁均在 `ead3e3d9edc6b9fa43b40e592e7e4d6bb6cd4ec8` 上复跑，工作区干净。

## 2. 七类门禁

均在被测产品提交上执行。未关闭校验，未用跳过替代通过。

| #   | 实际命令                                                                  | 退出码    | 通过 / 失败 / 忽略             | 简短结果                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------- | --------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `cargo check`（`src-tauri`）                                              | 0         | 编译通过                       | 无 error。依赖侧仍有 future-incompat 提示。                                                                                                                                  |
| 2   | `cargo test`（`src-tauri`）                                               | 0         | 426 / 0 / 20                   | lib 单测 426 通过、20 忽略。忽略项为基线既有忽略。                                                                                                                           |
| 2b  | `cargo test reader::`                                                     | 0         | 71 / 0 / 0                     | Reader 专项 71 条全部通过，含 M1 回归。                                                                                                                                      |
| 3   | `cargo clippy`（`src-tauri`）                                             | 0         | 通过                           | 无 error。仍有基线既有 warning（`clipboard.rs`、`managers/model.rs`），未当作失败。                                                                                          |
| 4   | `bunx tsc --noEmit`                                                       | 0         | 类型检查通过                   | 无类型错误。                                                                                                                                                                 |
| 5   | `bun run test:frontend`                                                   | 0         | 4 个脚本通过 / 0 失败 / 0 跳过 | 仓库无 Jest 计数器。四个脚本均打印全部断言通过。断言合计：keyboard 14、readerLogic 11、portableInstaller 6、clipboard 2。clipboard 失败路径会打印预期错误，脚本仍以 0 退出。 |
| 6   | `cargo fmt -- --check`；`bunx prettier --check .`；`bun run format:check` | 0 / 0 / 0 | 格式通过                       | Rust 与前端格式检查均通过。                                                                                                                                                  |
| 7   | `bun run check:translations`                                              | 0         | 29 份语言文件 key 齐全         | 参考语言 692 个 key。                                                                                                                                                        |

本次没有因缺少依赖而失败或无法执行的门禁。

## 3. 先复现的风险

基线把 AX `CFRange` 的 UTF-16 下标直接当 UTF-8 字节下标用。合成串 `你好world` 上，选区 `world` 的 UTF-16 起点是 2，按字节切会得到乱码，正确 UTF-8 切片才是 `world`。

网页 CRLF 原文 `foo\r\nbar` 若先归一成 LF，再用归一化下标 4 去切原文，会切到 `\nba`，而不是 `bar`。正确做法是把换行对齐映射回原位置。

上述两点都先在基线逻辑上观察到，再补换算与单测。

## 4. 关键 M2 用例

以下均为合成数据单测，不代表真机操作已通过。

### 选区精确对齐

| 用例                                     | 结果                                                                                                                     |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| 中文与全角标点双向换算                   | 通过 `chinese_and_fullwidth_punctuation_convert_both_ways`、`fullwidth_comma_before_selection_does_not_shift_the_slice`  |
| 禁止把 UTF-16 当 UTF-8 字节切            | 通过 `treating_utf16_as_utf8_bytes_is_rejected_by_conversion`                                                            |
| 代理对 Emoji 往返，截断代理对停止        | 通过 `surrogate_pair_emoji_round_trip_and_truncated_pair_stops`                                                          |
| 前后重复文字靠 AX 范围区分，无提示则拒绝 | 通过 `repeated_text_uses_the_ax_range_and_refuses_an_ambiguous_search`                                                   |
| 候选稿变长仍保留前后文                   | 通过 `candidate_length_change_keeps_prefix_and_suffix`、`mixed_chinese_emoji_utf16_range_replaces_only_the_selection`    |
| CRLF / LF 映射回原位置                   | 通过 `crlf_hint_maps_to_original_positions_not_normalized_indexes`、`lf_document_accepts_crlf_selected_text_when_unique` |
| 越界停止                                 | 通过 `out_of_bounds_range_stops`                                                                                         |
| 已知换行等价回读可判成功                 | 通过 `crlf_readback_counts_as_known_newline_equivalence`                                                                 |

### 可编辑性与一次采用

| 用例                               | 结果                                                                                               |
| ---------------------------------- | -------------------------------------------------------------------------------------------------- |
| 仅 AXEnabled 不能证明可写          | 通过 `ax_enabled_alone_does_not_prove_writable`                                                    |
| 只读网页不可采用                   | 通过 `readonly_web_selection_cannot_adopt`、`readonly_session_cannot_begin_adopt`                  |
| 可写后转只读零粘贴                 | 通过 `writable_turning_readonly_refuses_without_paste`、`writable_then_readonly_must_refuse_adopt` |
| 忽略粘贴只尝试一次且不报成功       | 通过 `ignored_paste_is_unconfirmed_and_never_retried`                                              |
| 空白偏差提示可能已写入，不二次粘贴 | 通过 `whitespace_drift_is_maybe_written_and_does_not_retry`                                        |
| 页面已变但无法确认时不报成功       | 通过 `suspected_write_is_not_reported_as_success`                                                  |
| 连点采用只放行一次                 | 通过 `second_adopt_click_is_ignored_while_the_first_is_in_flight`                                  |
| 前端只读隐藏采用、仍可复制         | 通过 `readerLogic.test.ts`                                                                         |

只读目标仍可走首答、追问和复制；无法确认可写不放行采用。

### 防误触与滚动

| 用例                                                                      | 结果                                                                 |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| 99ms 不触发                                                               | 通过 `ninety_nine_ms_does_not_fire`                                  |
| 100ms 触发一次                                                            | 通过 `one_hundred_ms_fires_once`                                     |
| 注入阈值                                                                  | 通过 `injected_threshold_is_honored`                                 |
| 组合键路过与修饰键滚动取消                                                | 通过 `passing_combo_and_modifier_scroll_cancel`                      |
| 一次按键周期至多一次                                                      | 通过 `one_cycle_fires_at_most_once`                                  |
| 阅读 / 等模型 / 录音 / 显示候选稿四阶段忽略滚轮、触控板、惯性、修饰键滚动 | 通过 `four_stages_ignore_wheel_trackpad_inertia_and_modifier_scroll` |
| 滚动后的假外点不收卡                                                      | 通过 `outside_click_after_scroll_is_not_a_dismiss`                   |
| 真实外点与 Esc 仍收起                                                     | 通过 `real_outside_click_and_escape_still_dismiss`                   |

默认 `reader_hold_ms` 为 100。测试可用 `set_hold_ms_override`，运行时也可用 `HANDY_READER_HOLD_MS` 注入。

### 富格式备份与并发

| 用例                                     | 结果                                                                            |
| ---------------------------------------- | ------------------------------------------------------------------------------- |
| 纯文本 / HTML / RTF 独立深拷贝并原样恢复 | 通过 `rich_formats_are_independently_deep_copied_and_restored`                  |
| 4 MiB 整可备份                           | 通过 `four_mib_exactly_is_allowed_and_one_more_byte_is_refused`                 |
| 4 MiB + 1 字节拒绝                       | 同上                                                                            |
| 保密 / 瞬态标记拒绝，不降级成只留纯文本  | 通过 `sensitive_markers_and_file_references_refuse_without_plain_text_fallback` |
| 文件引用拒绝                             | 同上                                                                            |
| 多条目拒绝                               | 通过 `multiple_items_are_refused`                                               |
| 中途同文新复制仍保留用户副本             | 通过 `same_text_newer_copy_is_not_overwritten`                                  |
| 听写先占，采用 / 复制立即失败            | 通过 `dictation_first_blocks_reader_adopt_and_copy`                             |
| Reader 先占，听写立即失败且不排队        | 通过 `reader_first_blocks_dictation_without_queueing`                           |
| 成功 / 拒绝 / 取消 / Drop 均释放         | 通过 `success_refuse_cancel_and_drop_all_release`                               |

后来者立即失败，不抢焦、不阻塞、不排队。听写侧用非抢焦 notice 提示剪贴板占用。

### 无语音保护

| 用例                                         | 结果                                                    |
| -------------------------------------------- | ------------------------------------------------------- |
| 空白、静音、noSpeech、静音误转文字都不进模型 | 通过 `blank_silence_and_nospeech_never_call_the_model`  |
| 有效语音仍进入追问                           | 通过 `valid_speech_still_reaches_the_follow_up_model`   |
| 空语音后保留选文、讨论与候选稿，可再追问     | 通过 `empty_speech_keeps_selection_reply_and_candidate` |
| 旧回复不能覆盖新一轮                         | 通过 M1 `stale_reply_cannot_overwrite_a_newer_round`    |

### M1 回归

选区判定、麦克风互斥、卡片轮次、写回核验、Reader 身份与默认快捷键等 M1 用例仍在 `cargo test reader::` 中通过。Fn / Ctrl+Fn 默认值未改。

## 5. 语言资源

相对基线，29 个 `src/i18n/locales/*/translation.json` 只新增同一组 key，未删既有译文。

| Key                         | 用途                     |
| --------------------------- | ------------------------ |
| `errors.clipboardBusyTitle` | 听写侧剪贴板占用标题     |
| `errors.clipboardBusy`      | 听写侧剪贴板占用说明     |
| `reader.copyOnly`           | 只读目标引导复制         |
| `reader.clipboardBusy`      | 卡片内剪贴板占用         |
| `reader.clipboardUnsafe`    | 剪贴板无法安全备份       |
| `reader.maybeWritten`       | 可能已写入，请先核对页面 |

`en`、`zh` 写了对应语言文案。其余语言目前是英文占位，只保证 key 存在。这不属于第四棒全面多语言收口。

## 6. 遗留告警

- `cargo clippy` 退出码 0，但仍打印基线既有 warning：`clipboard.rs` 的 `question_mark`，以及 `managers/model.rs` 的 `useless_borrows_in_formatting`。
- 依赖 `block v0.1.6` 仍有 future-incompat 提示。
- `cargo test` 忽略 20 条，均为基线既有忽略。

这些都没有让门禁失败。

## 7. 云端无法验证的 macOS 真机未测项

以下项目本次未做真机操作验证，不能用单测结果代替：

1. 真机 AX 读取：UTF-16 选区、只读网页、可写控件、密码或敏感区
2. 真机 Ctrl+Option 按住 100ms、短擦、组合键路过、修饰键滚动
3. 阅读 / 等模型 / 录音 / 候选稿四阶段的滚轮、触控板双指、松手惯性
4. 真实外点、Esc、确认写入后收起，以及非抢焦卡片
5. 浏览器或其他前台应用中的标准粘贴、回读确认、一次原生撤销
6. 真机富格式剪贴板（HTML / RTF）、密码管理器标记、文件引用、超过 4 MiB
7. Fn / Ctrl+Fn 听写粘贴与 Reader 采用 / 复制的真机并发
8. 真机静音、noSpeech 与本地转写，确认不外传音频
9. 与原版 Handy 共存，以及系统权限项可区分

第三棒、第四棒范围本次未做。
