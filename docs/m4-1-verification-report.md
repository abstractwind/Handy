# Handy Reader M4.1 脱敏验证报告

本报告只记录 M4.1 读者回应、隐私确认、停发隔离、容量跳过活跃轮次，以及异机一键打包。不改 `docs/m1-verification-report.md`、`docs/m2-verification-report.md`、`docs/m3-verification-report.md`、`docs/m3-followup-verification-report.md`、`docs/m4-verification-report.md`、`docs/m4-followup-verification-report.md`。

## 1. 被测提交

| 项               | 值                                         |
| ---------------- | ------------------------------------------ |
| 基线分支         | `reader-main`                              |
| 基线提交         | `1731a2347f150312b2d46b4514d4ba556ef0283d` |
| 本分支           | `cursor/handy-fork-item106-start-r1-23e5`  |
| 最终被测产品提交 | `f819b5dd8f21ca0712a677929247ec2841627681` |
| 本报告           | 仅新增本文件。产品提交与本报告提交分开标识 |

启动时已核对：公开 Fork 的 `reader-main` 与本地 HEAD 均为 `1731a2347f150312b2d46b4514d4ba556ef0283d`。复跑环境为云端 macOS。只用合成选文、合成口述、临时草稿目录和模拟模型载荷，未使用真实账号、凭据、私人选文、剪贴板或个人录音。模拟载荷与真实模型调用分开：单测只解析本地 JSON，不访问外部模型服务。

## 2. 全部门禁

均在最终被测产品提交对应的产品代码上执行。未关闭校验，未用跳过替代通过。

| #   | 实际命令                                                                  | 退出码    | 通过 / 失败 / 忽略             | 简短结果                                                                                                                                             |
| --- | ------------------------------------------------------------------------- | --------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `cargo test`（`src-tauri`）                                               | 0         | 522 / 0 / 20                   | lib 单测 522 通过、20 忽略。忽略项为基线既有忽略。main 与 doc-tests 为 0                                                                             |
| 1b  | `cargo test --features reader`（`src-tauri`）                             | 0         | 522 / 0 / 20                   | 与默认套件相同计数，Reader 特性打开后全量通过                                                                                                        |
| 1c  | `cargo test --features reader reader::`                                   | 0         | 167 / 0 / 0                    | Reader 专项 167 条全部通过，含 M1–M4 回归与 M4.1 新用例                                                                                              |
| 2   | `bun run test:frontend`                                                   | 0         | 6 个脚本通过 / 0 失败 / 0 跳过 | keyboard、readerLogic、recoverLogic、readerBuild、portableInstaller、clipboard 均打印全部断言通过。clipboard 失败路径会打印预期错误，脚本仍以 0 退出 |
| 3   | `bunx tsc --noEmit`                                                       | 0         | 类型检查通过                   | 无类型错误                                                                                                                                           |
| 4   | `bun run build`                                                           | 0         | 前端生产构建通过               | 产出主窗口与 Reader 卡片资源                                                                                                                         |
| 5   | `bun run check:translations`                                              | 0         | 29 份语言文件 key 齐全         | 参考语言 724 个 key                                                                                                                                  |
| 6   | `cargo clippy`（`src-tauri`）                                             | 0         | 通过                           | 无 error。仍有基线既有 warning（`clipboard.rs`、`managers/model.rs`）                                                                                |
| 7   | `cargo fmt -- --check`；`bunx prettier --check .`；`bun run format:check` | 0 / 0 / 0 | 格式通过                       | Rust 与前端格式检查均通过                                                                                                                            |
| 8   | `bun run build:reader`                                                    | 0         | Handy Reader 打包通过          | 见第 6 节                                                                                                                                            |

本次没有因缺少依赖而失败或无法执行的门禁。

## 3. 关键正反例

以下均为合成数据单测，不代表真机操作已通过。合成选文为「合成选文：河流为何改道。」一类短句。

### 首答四种取舍与字数

| 用例                                                                    | 结果                                                            |
| ----------------------------------------------------------------------- | --------------------------------------------------------------- |
| 提问 / 最小修改 / 换角度 / 讲回核心，且单行、不超过 80 字、不产出候选稿 | 通过 `first_read_four_kinds_stay_single_line_and_within_eighty` |
| 超长或多行首答被压成单行并截到 80 字                                    | 通过 `first_read_sanitizer_flattens_and_caps_length`            |

### 结构化改稿，不再走本地词组白名单

| 用例                                                        | 结果                                                                                                            |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| 自然改写口吻、不含旧关键词，仍可按 `replace` 得到完整替换稿 | 通过 `natural_rewrite_uses_structured_replace_not_keywords`                                                     |
| 陌生同义表达可出稿；否定句即使含改稿词也只讨论              | 通过 `unfamiliar_synonym_and_negation_do_not_use_a_local_whitelist`                                             |
| 「我说明白了吗」「你听懂了吗」「先别改」只给讨论反馈        | 通过 `confirmation_and_hold_off_never_become_candidates`                                                        |
| 澄清后生成完整替换稿                                        | 通过 `clarification_then_replace_yields_a_full_draft`                                                           |
| 返回不完整或非结构化时，解释不得升格为候选稿                | 通过 `incomplete_or_unstructured_output_never_promotes_explanation`                                             |
| 模拟载荷不含真实模型调用                                    | 通过 `mock_payloads_are_local_and_do_not_call_a_real_model`、`mock_structured_replace_is_not_a_real_model_call` |

### 首次隐私确认

| 用例                                                 | 结果                                                                                                                                        |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| 首次快捷键、反复按键、取消、收起均为零请求且不记同意 | 通过 `first_cancel_repeat_and_collapse_send_nothing_and_do_not_consent`、`privacy_cancel_makes_zero_requests_and_restart_remembers_confirm` |
| 确认后持久化，重启不再弹确认                         | 通过 `confirm_persists_and_allows_exactly_one_first_send`                                                                                   |
| 选区丢失、漂移、敏感或不可读不发送                   | 通过 `drifted_lost_sensitive_or_unreadable_selection_is_not_sent`                                                                           |
| 其他发送入口不能绕过未确认状态                       | 通过 `other_send_entries_cannot_bypass_missing_consent`                                                                                     |

### 停发、Esc / 失焦与隔离

| 用例                                                                   | 结果                                                                                                                           |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| 转写中或等待模型时停发，迟到转写 / 保存 / 模型回调不发请求、不重开卡片 | 通过 `stop_send_during_transcribe_or_wait_blocks_late_callbacks`                                                               |
| 停发片段不进入后续新口述出站全文                                       | 通过 `stop_send_isolates_pending_speech_from_the_next_outbound`、`later_speech_and_single_retry_keep_isolated_fragments_apart` |
| 明确重试只发送指定片段，不夹带其他停发内容                             | 同上                                                                                                                           |
| 上一轮正常生成后继续补充，仍按序合并                                   | 通过 `successful_follow_up_still_merges_in_order`、`normal_follow_up_still_merges_in_order`                                    |
| 等待模型时 Esc 走停发，隐私确认卡 Esc 只收起且不记同意                 | 通过 `scene_one_interrupts_opening_recording_and_transcribing`、`privacy_confirm_escape_collapses_without_consent`             |

既有 M3 打断用例仍通过：普通听写与 Reader 互不误停，空闲 Esc 仍可收卡。

### 容量跳过活跃轮次

| 用例                                                   | 结果                                                                                   |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| 条数超限时跳过浮窗活跃轮次及其音频，淘汰最旧非活跃条目 | 通过 `count_eviction_skips_the_active_round_and_its_audio`                             |
| 字节超限时同样跳过活跃轮次及其音频                     | 通过 `byte_eviction_skips_the_active_round_and_its_audio`                              |
| 24 小时、删除、采用清理与墓碑防复活规则未改            | 既有 `ttl_boundary_expires_at_exactly_24h_and_clears_audio`、采用 / 删除补证用例仍通过 |

### 构建脚本与默认 Handy 隔离

| 用例                                                                            | 结果                                         |
| ------------------------------------------------------------------------------- | -------------------------------------------- |
| `tauri:reader` 含 `tauri build`、独立配置，且 `-- --features reader` 在配置之后 | 通过 `readerBuild.test.ts`                   |
| `build:reader` 转到 `tauri:reader`                                              | 同上                                         |
| 默认 `tauri` / `build` 脚本不含 Reader 配置                                     | 同上                                         |
| 默认 Handy 仍为 `Handy` / `com.pais.handy` / `0.10.3`                           | 同上，且 `src-tauri/tauri.conf.json` 无 diff |

## 4. 语言

| 项           | 结果                                                                                                                                                          |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| zh           | 隐私告知、开启并读这段、取消、停发、停发后保留、隔离提示均为中文                                                                                              |
| zh-TW        | 上述新文案为繁体中文。`errors.microphoneBusyTitle` 改为「麥克風使用中」，`errors.microphoneBusy` 改为「麥克風正在使用。請先結束或取消目前的錄音，再試一次。」 |
| en           | 对应英文告知、确认、取消、停发与隔离提示齐全                                                                                                                  |
| 其他 26 语种 | 新 key 已补齐，文案暂与英文参考一致                                                                                                                           |
| 29 语种      | `check:translations` 通过，参考语言 724 个 key，键集合一致                                                                                                    |

## 5. 遗留告警

- `cargo clippy` 退出码 0，但仍打印基线既有 warning。
- 依赖 `block v0.1.6` 仍有 future-incompat 提示。
- `cargo test` 忽略 20 条，均为基线既有忽略。
- 前端生产构建仍提示部分 chunk 大于 500 kB。
- `build:reader` 使用临时签名 `-`，并跳过公证，因为当前环境没有公证凭据。这不影响产物名称、标识和版本核对。

这些都没有让门禁失败。

## 6. 打包产物

在云端 macOS 上实际执行 `bun run build:reader`，退出码 0。

| 项               | 观测                                                                                                                                  |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| 应用名           | `Handy Reader`                                                                                                                        |
| Bundle ID        | `com.handy.reader`                                                                                                                    |
| 版本             | `0.10.3-reader.0.2`                                                                                                                   |
| 应用相对路径     | `src-tauri/target/release/bundle/macos/Handy Reader.app`                                                                              |
| 磁盘映像相对路径 | `src-tauri/target/release/bundle/dmg/Handy Reader_0.10.3-reader.0.2_aarch64.dmg`                                                      |
| 默认 Handy       | `src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml` 无 diff。产品名仍为 `Handy`，Bundle ID 仍为 `com.pais.handy`，版本仍为 `0.10.3` |

产物留在本机构建目录，未写入仓库。它们会随工作区清理而消失，需要时按下面指引重打。

为让独立配置能通过当前 Tauri 校验，Reader 配置改为引用 `src-tauri/Info.reader.plist`，并关闭 Reader 包的 updater 产物。默认 Handy 配置未改。

## 7. 未测项

以下项目本次未做真机操作验证，不能用单测或打包结果代替：

1. 真机首次 Ctrl+Option 的非抢焦隐私卡、确认后只发一次首答
2. 真机确认前反复按键、取消或收起后确认零模型请求
3. 真机转写中 / 等待模型时点击「停发」，以及 Esc、失焦后的停发保护
4. 真机停发后查看、复制、逐条重试隔离片段
5. 真机后续新口述确认出站内容不含停发片段
6. 真机容量打满时活跃讨论及其音频不被淘汰
7. 真机辅助功能与麦克风授权后的完整朗读流程
8. 真机与原版 Handy 共存，以及系统权限项可区分

## 8. 另一台 Mac 测试指引

1. 安装 Rust（latest stable）、Bun、Xcode Command Line Tools、CMake。
2. 克隆公开 Fork 的长期主干：`git clone <fork-url> && cd Handy && git checkout reader-main`。本轮改动尚未合入 `reader-main`，测试时需再检出被测产品提交 `f819b5dd8f21ca0712a677929247ec2841627681`。
3. 安装依赖：`bun install`。如缺 VAD 模型，按仓库说明放到 `src-tauri/resources/models/`。
4. 一条命令打包：`bun run build:reader`。
5. 实际产物相对路径：
   - `src-tauri/target/release/bundle/macos/Handy Reader.app`
   - `src-tauri/target/release/bundle/dmg/Handy Reader_0.10.3-reader.0.2_aarch64.dmg`
6. 打开应用后，在系统设置中分别授予辅助功能与麦克风权限。Handy Reader 的 Bundle ID 是 `com.handy.reader`，与原版 Handy 的 `com.pais.handy` 分开。
7. 首次朗读前应先看到隐私确认卡；确认前不应发出模型请求。
