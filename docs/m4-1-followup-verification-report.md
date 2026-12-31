# Handy Reader M4.1 定向补验报告

本报告对应 M4.1 隐私、停发与干净目录打包补验，不替代 `docs/m4-1-verification-report.md`。原 M4.1 报告仍记录首轮产品提交 `f819b5dd8f21ca0712a677929247ec2841627681`。本次因补发送路径用例，门禁在新的产品提交上重跑。

## 1. 被测提交

| 项                 | 值                                                      |
| ------------------ | ------------------------------------------------------- |
| 本分支             | `cursor/handy-fork-item106-start-r1-23e5`               |
| 补验前交付提交     | `73f726008710a9887672b1fc4b949fa2c3ee9980`              |
| 补验前产品提交     | `f819b5dd8f21ca0712a677929247ec2841627681`              |
| 最终被测产品提交   | `d59a4c5ec55592dc1cd93c25fd57aa9c2f9d8545`              |
| 代码或测试是否变更 | 是。只新增发送路径补证单测，未改产品逻辑                |
| 本报告             | 仅新增本文件，不改首份 M4.1 报告，也不改 M1–M4 既有报告 |

启动时已核对本分支 HEAD 为 `73f726008710a9887672b1fc4b949fa2c3ee9980`，`reader-main` 仍为 `1731a2347f150312b2d46b4514d4ba556ef0283d`。复跑环境为云端 macOS。只用合成选文、合成标记片段、临时草稿目录和模拟模型服务，未使用真实账号、凭据、私人选文、剪贴板或个人录音。

本轮未发现需要改产品代码的范围内缺陷。补证夹具按生产路径组装完整请求载荷：选文、讨论摘要、本轮口述。

## 2. 全部门禁

均在最终被测产品提交 `d59a4c5ec55592dc1cd93c25fd57aa9c2f9d8545` 上执行。未关闭校验，未用跳过替代通过。

| #   | 实际命令                                                                  | 退出码    | 通过 / 失败 / 忽略             | 简短结果                                                                                          |
| --- | ------------------------------------------------------------------------- | --------- | ------------------------------ | ------------------------------------------------------------------------------------------------- |
| 1   | `cargo test`（`src-tauri`）                                               | 0         | 532 / 0 / 20                   | lib 单测 532 通过、20 忽略。忽略项为基线既有忽略                                                  |
| 1b  | `cargo test --features reader`（`src-tauri`）                             | 0         | 532 / 0 / 20                   | Reader 特性打开后全量通过                                                                         |
| 1c  | `cargo test --features reader reader::`                                   | 0         | 177 / 0 / 0                    | Reader 专项 177 条全部通过，含本次 10 条补证                                                      |
| 2   | `bun run test:frontend`                                                   | 0         | 6 个脚本通过 / 0 失败 / 0 跳过 | keyboard、readerLogic、recoverLogic、readerBuild、portableInstaller、clipboard 均打印全部断言通过 |
| 3   | `bunx tsc --noEmit`                                                       | 0         | 类型检查通过                   | 无类型错误                                                                                        |
| 4   | `bun run build`                                                           | 0         | 前端生产构建通过               | 产出主窗口与 Reader 卡片资源                                                                      |
| 5   | `bun run check:translations`                                              | 0         | 29 份语言文件 key 齐全         | 参考语言 724 个 key                                                                               |
| 6   | `cargo clippy`（`src-tauri`）                                             | 0         | 通过                           | 无 error。仍有基线既有 warning                                                                    |
| 7   | `cargo fmt -- --check`；`bunx prettier --check .`；`bun run format:check` | 0 / 0 / 0 | 格式通过                       | Rust 与前端格式检查均通过                                                                         |

## 3. 停发、Esc 与失焦

合成选文「合成选文：河流为何改道。」，首答「核心是河流为何改道。」。每个场景使用互不相同的标记。模拟服务记录完整载荷，不访问真实模型。

「转写中」表示口述尚未形成可发送转写，停发后迟到转写才到达。「已获转写等待回复」表示转写已写入本机，并且请求已经交给模拟服务。

尚未发出的场景保证零发送。已经送达的场景只记录取消与迟到结果丢弃，不宣称服务端已收文字被撤回。

| 阶段     | 动作       | 标记                | 请求数 | 载荷含该标记         | 迟到结果改写新一轮 | 卡片可找回 | 草稿可找回 | 用例                                                             |
| -------- | ---------- | ------------------- | ------ | -------------------- | ------------------ | ---------- | ---------- | ---------------------------------------------------------------- |
| 转写中   | 点击停发   | `MARK_TX_STOP_A7`   | 0      | 无                   | 否                 | 是         | 是         | `transcribing_click_stop_sends_zero_and_keeps_marker`            |
| 转写中   | Esc        | `MARK_TX_ESC_B3`    | 0      | 无                   | 否                 | 是         | 是         | `transcribing_escape_sends_zero_and_keeps_marker`                |
| 转写中   | 失焦切应用 | `MARK_TX_BLUR_C9`   | 0      | 无                   | 否                 | 是         | 是         | `transcribing_app_switch_sends_zero_and_keeps_marker`            |
| 等待回复 | 点击停发   | `MARK_WAIT_STOP_D2` | 1      | 仅早先已送出的那一次 | 否                 | 是         | 是         | `waiting_click_stop_discards_late_reply_without_claiming_recall` |
| 等待回复 | Esc        | `MARK_WAIT_ESC_E5`  | 1      | 仅早先已送出的那一次 | 否                 | 是         | 是         | `waiting_escape_discards_late_reply_without_claiming_recall`     |
| 等待回复 | 失焦切应用 | `MARK_WAIT_BLUR_F8` | 1      | 仅早先已送出的那一次 | 否                 | 是         | 是         | `waiting_app_switch_discards_late_reply_without_claiming_recall` |

等待回复阶段停发后，迟到模型回复 `LATE_MODEL_REPLY_SHOULD_DROP` 不能写回卡片。卡片保持可见，隔离片段仍在。

## 4. 连续过程与完整载荷

连续过程：等待回复时失焦中断 → 迟到模型回调到达 → 从本地草稿恢复讨论 → 再开口述 `MARK_NEW_SPEECH_J6`。

| 步骤                 | 观测                                                   |
| -------------------- | ------------------------------------------------------ |
| 失焦停发后           | 请求数仍为 1；迟到回复未改写本轮                       |
| 恢复讨论             | 隔离片段 `MARK_WAIT_BLUR_F8` 仍在                      |
| 再开口述后的完整载荷 | 含选文、讨论摘要和新口述标记；不含 `MARK_WAIT_BLUR_F8` |
| 请求数               | 变为 2，第二次只发送新口述                             |

用例：`blur_late_callback_restore_then_new_speech_omits_isolated_markers`。

两条隔离片段与单条重试：

| 项                                                 | 观测                                             |
| -------------------------------------------------- | ------------------------------------------------ |
| 先停发 `MARK_ISO_ONE_G1`，再停发 `MARK_ISO_TWO_H4` | 隔离列表 2 条                                    |
| 只重试第一条                                       | 新载荷的 Spoken follow-up 仅为 `MARK_ISO_ONE_G1` |
| 夹带检查                                           | 不含 `MARK_ISO_TWO_H4`，也不含新口述标记         |

用例：`explicit_retry_sends_only_the_named_isolated_marker`。

正常在途追问：

| 项                                                              | 观测                               |
| --------------------------------------------------------------- | ---------------------------------- |
| 第一句 `MARK_MERGE_ONE_K2` 正常生成后，再补 `MARK_MERGE_TWO_L7` | 出站口述按序合并为两行             |
| 完整载荷                                                        | 两个标记都在，且前者出现在后者之前 |

用例：`normal_in_flight_follow_up_still_merges_in_order`。

载荷形状用例 `mock_service_records_history_summary_and_spoken_together` 确认模拟服务收到的是完整请求，而不是只截取口述字段。

## 5. 干净目录开箱打包

在云端 macOS 的干净临时目录中，从本轮最终被测产品提交重新克隆。克隆后没有 `node_modules`、没有 `src-tauri/target`、没有旧的 `Handy Reader.app`。未复制前轮未跟踪模型、配置或旧产物。

| 步骤                   | 结果                                                                                 |
| ---------------------- | ------------------------------------------------------------------------------------ |
| 检出最终被测产品提交   | 成功                                                                                 |
| VAD 资源               | 克隆即带上已跟踪文件 `src-tauri/resources/models/silero-vad-v6.2-F32.gguf`，无需另下 |
| `bun install`          | 退出码 0                                                                             |
| `bun run build:reader` | 退出码 0                                                                             |
| 应用名                 | `Handy Reader`                                                                       |
| Bundle ID              | `com.handy.reader`                                                                   |
| 版本                   | `0.10.3-reader.0.2`                                                                  |
| 应用相对路径           | `src-tauri/target/release/bundle/macos/Handy Reader.app`                             |
| 磁盘映像相对路径       | `src-tauri/target/release/bundle/dmg/Handy Reader_0.10.3-reader.0.2_aarch64.dmg`     |

Reader 配置关闭了 updater 产物，因此这次干净打包只产出 `.app` 和 `.dmg`，不再生成 updater 用的 `.app.tar.gz`。这不影响本地安装包本身。默认 Handy 的 `src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml` 无 diff，产品名仍为 `Handy`，Bundle ID 仍为 `com.pais.handy`，版本仍为 `0.10.3`。

构建使用临时签名 `-`，并跳过公证，因为当前环境没有公证凭据。

## 6. 遗留告警

- `cargo clippy` 退出码 0，但仍打印基线既有 warning。
- 依赖 `block v0.1.6` 仍有 future-incompat 提示。
- `cargo test` 忽略 20 条，均为基线既有忽略。
- 前端生产构建仍提示部分 chunk 大于 500 kB。

这些都没有让门禁失败。

## 7. 未测项

以下项目本次仍未做真机操作验证，不能用单测或干净目录打包代替：

1. 真机点击「停发」、按 Esc、失焦切应用后的卡片与草稿找回
2. 真机等待回复时停发后，确认迟到模型结果不会改写新一轮
3. 真机恢复讨论后再口述，确认出站内容不含停发标记
4. 真机对两条隔离片段只重试其中一条
5. 真机辅助功能与麦克风授权后的完整朗读流程
6. 真机与原版 Handy 共存

## 8. 另一台 Mac 短指引

1. 安装 Rust latest stable、Bun、Xcode Command Line Tools、CMake。
2. 克隆公开 Fork：`git clone https://github.com/abstractwind/Handy.git && cd Handy`。
3. 若改动尚未合入 `reader-main`：`git fetch origin cursor/handy-fork-item106-start-r1-23e5 && git checkout d59a4c5ec55592dc1cd93c25fd57aa9c2f9d8545`。
4. 若已经合入 `reader-main`：`git checkout reader-main && git pull`，再直接构建。
5. 确认 VAD 文件存在：`src-tauri/resources/models/silero-vad-v6.2-F32.gguf`。当前仓库已跟踪该文件，克隆后一般不用另下。若该文件缺失，再执行：

```bash
mkdir -p src-tauri/resources/models
curl -L -o src-tauri/resources/models/silero-vad-v6.2-F32.gguf https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/main/silero-vad-v6.2-F32.gguf
```

6. 安装依赖：`bun install`。
7. 一条命令打包：`bun run build:reader`。
8. 产物相对路径：
   - `src-tauri/target/release/bundle/macos/Handy Reader.app`
   - `src-tauri/target/release/bundle/dmg/Handy Reader_0.10.3-reader.0.2_aarch64.dmg`
9. 打开应用后，在系统设置中分别授予辅助功能与麦克风权限。Handy Reader 的 Bundle ID 是 `com.handy.reader`，与原版 Handy 的 `com.pais.handy` 分开。
10. 首次朗读前应先看到隐私确认卡；确认前不应发出模型请求。
