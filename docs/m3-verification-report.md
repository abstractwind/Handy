# Handy Reader M3 脱敏验证报告

## 1. 被测提交

| 项           | 值                                                                                                    |
| ------------ | ----------------------------------------------------------------------------------------------------- |
| 基线分支     | `cursor/handy-fork-item103-start-r1-2631`                                                             |
| 基线提交     | `e623ceca059feb391d9274e0eaad5b73e479a56f`                                                            |
| 本分支       | `cursor/handy-fork-item104-start-r1-d8b7`                                                             |
| 被测产品提交 | `4b0f968f12aab9229075a1a3e307072ee483cbe4`                                                            |
| 本报告       | 仅新增本文件，不改功能代码，不改 `docs/m1-verification-report.md` 与 `docs/m2-verification-report.md` |

启动时已核对：工作分支基于上述基线提交，HEAD 与基线一致。复跑环境为云端 macOS。未使用真实账号、凭据、录音、选文或剪贴板内容。合成数据只出现在单测里。

产品提交与本报告提交分开。门禁均在 `4b0f968f12aab9229075a1a3e307072ee483cbe4` 上复跑，工作区干净。

## 2. 七类门禁

均在被测产品提交上执行。未关闭校验，未用跳过替代通过。

| #   | 实际命令                                                                  | 退出码    | 通过 / 失败 / 忽略             | 简短结果                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------- | --------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `cargo check`（`src-tauri`）                                              | 0         | 编译通过                       | 无 error。依赖侧仍有 future-incompat 提示。                                                                                                                                  |
| 2   | `cargo test`（`src-tauri`）                                               | 0         | 460 / 0 / 20                   | lib 单测 460 通过、20 忽略。忽略项为基线既有忽略。                                                                                                                           |
| 2b  | `cargo test reader::`                                                     | 0         | 105 / 0 / 0                    | Reader 专项 105 条全部通过，含 M1/M2 回归。                                                                                                                                  |
| 3   | `cargo clippy`（`src-tauri`）                                             | 0         | 通过                           | 无 error。仍有基线既有 warning（`clipboard.rs`、`managers/model.rs`），未当作失败。                                                                                          |
| 4   | `bunx tsc --noEmit`                                                       | 0         | 类型检查通过                   | 无类型错误。                                                                                                                                                                 |
| 5   | `bun run test:frontend`                                                   | 0         | 4 个脚本通过 / 0 失败 / 0 跳过 | 仓库无 Jest 计数器。四个脚本均打印全部断言通过。断言合计：keyboard 14、readerLogic 23、portableInstaller 6、clipboard 2。clipboard 失败路径会打印预期错误，脚本仍以 0 退出。 |
| 6   | `cargo fmt -- --check`；`bunx prettier --check .`；`bun run format:check` | 0 / 0 / 0 | 格式通过                       | Rust 与前端格式检查均通过。                                                                                                                                                  |
| 7   | `bun run check:translations`                                              | 0         | 29 份语言文件 key 齐全         | 参考语言 707 个 key。                                                                                                                                                        |

本次没有因缺少依赖而失败或无法执行的门禁。

## 3. 关键 M3 用例

以下均为合成数据单测，不代表真机操作已通过。

### 松手长录

| 用例                                             | 结果                                                                  |
| ------------------------------------------------ | --------------------------------------------------------------------- |
| 开麦与首帧收音区分                               | 通过 `opening_is_not_listening_until_the_first_frame`                 |
| 跨过 120s，252s 仍收音并显示 04:12，且无时长上限 | 通过 `long_recording_crosses_120s_and_shows_04_12_at_252s`            |
| 自然停顿不停止、不自动提交，安静时电平回落       | 通过 `natural_pause_does_not_stop_or_submit`                          |
| 持续无有效输入提示检查麦克风，但不结束           | 通过 `sustained_silence_hints_to_check_the_mic_without_ending`        |
| 计时格式                                         | 通过 `format_elapsed_uses_minutes_and_seconds`、`readerLogic.test.ts` |
| 100ms 防误触与短擦取消仍在                       | 通过 M2 `ninety_nine_ms_does_not_fire`、`one_hundred_ms_fires_once`   |

Reader 录音时钟没有固定上限。`reader_duration_cap_ms()` 返回空。

### 保题与合并

| 用例                                         | 结果                                                                                                                                                    |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 首答未回即可开麦，迟到首答不换题             | 通过 `follow_up_can_start_before_the_first_reply`                                                                                                       |
| 已到首答在开口时被固定                       | 通过 `opening_the_mic_pins_the_arrived_first_reply`                                                                                                     |
| 连续补充按先后合并，重复段不追加             | 通过 `two_in_flight_supplements_merge_in_order_without_loss`、`repeating_the_same_segment_does_not_duplicate`、`consecutive_supplements_merge_in_order` |
| 长文默认一句，可展开看全文                   | 通过 `long_supplement_defaults_to_one_sentence`、`readerLogic.test.ts`                                                                                  |
| 旧回复不能覆盖新轮次，中断后不能复活已收起卡 | 通过 `stale_reply_cannot_overwrite_a_newer_round`、`late_reply_cannot_revive_or_overwrite_after_interrupt`                                              |
| 追问先复述理解、区分事实与推测、不硬补因果   | 通过 `follow_up_prompt_requires_understanding_and_one_useful_reply`                                                                                     |
| 未明确要求替换时不给候选稿                   | 通过 M1/M2 `candidate_requires_an_explicit_replacement_request`                                                                                         |

### 先保存再请求

| 用例                                   | 结果                                                                                                   |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| 有效转写先落盘并读回，再允许请求       | 通过 `persist_then_read_back_before_any_request`、`valid_speech_is_saved_and_read_back_before_request` |
| 落盘失败零请求                         | 通过 `persist_failure_blocks_the_model_request`、`persist_failure_makes_zero_requests`                 |
| 落盘成功后清理临时音频                 | 通过 `successful_persist_clears_temp_audio`                                                            |
| 空白 / 静音 / noSpeech 延续 M2 零请求  | 通过 `blank_silence_and_nospeech_never_call_the_model`、`silence_keeps_the_m2_zero_request_guard`      |
| 重试复用已落盘文本，并挡住并发重复提交 | 通过 `retry_reuses_the_persisted_transcript`、`retry_reuses_saved_text_and_blocks_a_second_submit`     |

### Esc 与中断

| 用例                                                                     | 结果                                                                                                               |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| 场景一：打开 / 录音 / 转写中 Esc 中断 Reader，转写时已释麦也不当闲卡收起 | 通过 `scene_one_interrupts_opening_recording_and_transcribing`                                                     |
| 场景二：闲卡可见且听写占麦时，Esc 只取消听写并保留卡片                   | 通过 `scene_two_cancels_dictation_and_keeps_the_card`                                                              |
| 场景三：无录音且不在转写时 Esc 收卡                                      | 通过 `scene_three_dismisses_an_idle_card`                                                                          |
| 仅浏览首答不凭空新增语音草稿                                             | 通过 `browsing_the_first_reply_does_not_invent_a_voice_draft`                                                      |
| 同次按键连发不误伤另一方                                                 | 通过 `key_repeat_does_not_hit_the_other_owner`                                                                     |
| 卡片隐藏后立即释放 Reader 的 Esc 拦截                                    | 通过 `hidden_card_releases_escape_immediately`                                                                     |
| 可见卡片消费 Esc                                                         | 通过 `visible_card_consumes_escape`                                                                                |
| 迟到开麦 / 转写 / 保存 / 回包不重开麦、不外发、不抢后来者麦克风          | 通过 `late_callbacks_never_reopen_request_or_steal_the_mic`、`releasing_the_mic_never_takes_it_from_a_later_owner` |
| 中断后下一次仍可再录                                                     | 通过 `a_fresh_turn_after_interrupt_can_record_again`                                                               |

外点与切应用在录音 / 转写阶段走同一套中断入口。滚动、惯性滚动和修饰键滚动仍不收卡，见 M2 指针用例。

### M1 / M2 回归

选区判定、麦克风互斥、卡片轮次、写回核验、只读复制、一次采用、剪贴板保护、滚动保卡、静音零请求等既有用例仍在 `cargo test reader::` 中通过。Fn / Ctrl+Fn 默认值未改。

## 4. 语言资源

相对基线，29 个 `src/i18n/locales/*/translation.json` 只新增同一组 key，未删既有译文。

| Key                       | 用途                       |
| ------------------------- | -------------------------- |
| `reader.openingMic`       | 正在打开麦克风             |
| `reader.listening`        | 正在听                     |
| `reader.transcribing`     | 正在转写                   |
| `reader.speakDirectly`    | 首答未到，可直接口述       |
| `reader.tapToStop`        | 再轻按一次结束             |
| `reader.checkMic`         | 无有效输入时提示检查麦克风 |
| `reader.recordFailed`     | 开麦失败，允许再试         |
| `reader.saveFailed`       | 落盘失败，未发请求         |
| `reader.retryKeep`        | 这段话还在 · 重试          |
| `reader.retry`            | 重试按钮                   |
| `reader.interruptedSaved` | 中断后草稿已留在本机       |
| `reader.mySupplement`     | 我的补充                   |
| `reader.expand`           | 展开完整转写               |
| `reader.collapse`         | 收起                       |
| `reader.copySupplement`   | 复制完整补充               |

`en`、`zh` 写了对应语言文案。其余语言目前是英文占位，只保证 key 存在。这不属于第四棒全面多语言收口。

## 5. 遗留告警

- `cargo clippy` 退出码 0，但仍打印基线既有 warning：`clipboard.rs` 的 `question_mark`，以及 `managers/model.rs` 的 `useless_borrows_in_formatting`。
- 依赖 `block v0.1.6` 仍有 future-incompat 提示。
- `cargo test` 忽略 20 条，均为基线既有忽略。

这些都没有让门禁失败。

## 6. 云端无法验证的 macOS 真机未测项

以下项目本次未做真机操作验证，不能用单测结果代替：

1. 真机 Ctrl+Option 轻按开录、松手持续录、再轻按结束，以及 100ms 短擦
2. 真机 3–5 分钟以上连续口述、自然停顿、波形起伏与 04:12 计时
3. 真机开麦失败、无输入提示、启动后首帧才切到「正在听」
4. 真机首答在途开麦、连续补充合并、长文展开与完整复制
5. 真机草稿落盘、断网 / 超时 / 模型失败后的原位重试
6. 真机 Esc 三种归属、外点、切应用，以及 Esc 不穿透宿主弹窗
7. 真机 Fn / Ctrl+Fn 听写与 Reader 卡片并存时的取消归属
8. 真机非抢焦卡片、滚动与惯性滚动保卡
9. 与原版 Handy 共存，以及系统权限项可区分

第四棒范围本次未做：历史顶部 24 小时恢复列表、到期与容量淘汰、墓碑机制、29 种语言全面润色。
