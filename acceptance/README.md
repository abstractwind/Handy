# Handy 离线开发验收页

本目录只提供可反复打开的本地验收页和操作说明。它不改 Handy 产品功能，不改日常听写路径，也不开发下一版。

基线：`cbde284ecdd9c157a9fea81ee7459b4967f9d840`（公开 fork `abstractwind/Handy` 当前托管提交）。

## 已核实的基线能力（只读，未改）

- Handy 是本地听写应用：快捷键录音，本地模型转写，再把文字送进当前输入位置。
- macOS 默认粘贴方式是 `CtrlV`（实际注入 Command+V 一类粘贴和弦，取决于现有实现），默认剪贴板处理是 `dont_modify`。
- 听写取消会在转写后、粘贴前检查取消代次；取消后不应再粘贴。
- 传统剪贴板粘贴会先保存再写回；可靠粘贴按读取回执恢复。这些都是产品路径，本验收页不调用它们。
- 仓库现有自动检查包括 `bun run format:check`、`bun run lint`、若干 `bun …test.ts` 脚本。Playwright 用例打的是产品开发服务器，不是本页。

本页能验证的范围：离线打开、合成样本展示、页面自身不访问剪贴板、不采集输入、不外联。

本页不能代替的范围：macOS 辅助功能是否识别选区、真实复制粘贴次数、Handy 产品端到端听写。这些必须由独立验收记录实际结果。

## 打开方式

1. 使用全新临时目录作为 Chrome 用户配置，不要用日常配置。
2. 用真实 Chrome 打开本地文件 `acceptance/offline.html`。本地 `file:` 页面不依赖外网。公开 Chrome 开关清单没有单独的离线开关，不要添加未经列出的参数。用下面两条真实开关阻止远程解析和后台联网：
   - `--host-resolver-rules=MAP * ~NOTFOUND`：远程主机名解析失败
   - `--disable-background-networking`：关闭后台网络请求
3. 关闭后再打开同一文件，确认合成中文、换行、英文和表情仍在。
4. 不要启动 Handy，不要读取默认用户资料，不申请权限，也不要更改系统权限。

示例（路径按本机实际位置替换，配置目录必须是一次性空目录）：

```bash
CHROME_USER_DATA="$(mktemp -d /private/tmp/handy-chrome.XXXXXXXX)"
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  --user-data-dir="$CHROME_USER_DATA" \
  --no-first-run \
  --disable-sync \
  --disable-background-networking \
  --host-resolver-rules="MAP * ~NOTFOUND" \
  "file:///ABS/PATH/acceptance/offline.html"
```

## 独立验收步骤

编码阶段不执行下列界面操作，也不把它们记为已通过。

### 1. 页面展示

反复打开本页，确认只读样本和文本框都显示：

```
【合成前缀】Handy验收甲
中间段：SELECT-ME Bravo 🎯
【合成后缀】Hello offline
English line: paste-target
```

截取操作前画面，保存为 `artifacts/handy-1.png`。画面里只能出现上述合成内容。

### 2. macOS 辅助功能选区

在文本框中选中中间段 `中间段：SELECT-ME Bravo 🎯`。

由当前测试进程通过 macOS 辅助功能读取选区。权限不够就记录实际返回，不要申请权限，也不要用网页脚本读数代替。

本编码交付不跑这一步。

### 3. 复制并粘贴一次

仅当独立验收确认云端 Mac 处于一次性隔离之后，才允许做下面这一次复制和一次粘贴。编码阶段和本页都禁止剪贴板访问。

1. 确认文本框仍是操作前完整合成样本，且开头结尾没有多余空格或空行：

```
【合成前缀】Handy验收甲
中间段：SELECT-ME Bravo 🎯
【合成后缀】Hello offline
English line: paste-target
```

2. 先复制，再选中间段。复制来源：页面上方只读样本块 `#synthetic-sample`。整块选中后复制一次。复制内容必须是下面这一整份纯合成样本，不要另编替换文本，也不要带上块外文字：

```
【合成前缀】Handy验收甲
中间段：SELECT-ME Bravo 🎯
【合成后缀】Hello offline
English line: paste-target
```

3. 复制完成后再点进文本框，只选中中间段这一行：`中间段：SELECT-ME Bravo 🎯`
4. 选中后不要再点页面其他位置，以免选区丢失。直接粘贴一次。若选区已丢失，先重新选中中间段，再粘贴一次。
5. 写入次数按验收者实际执行的粘贴动作计数，预期为 1。不要用页面读数计数。
6. 预期结果：前后内容保留，中间段被整份合成样本替换。文本框全文应为下面 7 行，截图须完整露出这 7 行：

```
【合成前缀】Handy验收甲
【合成前缀】Handy验收甲
中间段：SELECT-ME Bravo 🎯
【合成后缀】Hello offline
English line: paste-target
【合成后缀】Hello offline
English line: paste-target
```

写入后截图保存为 `artifacts/handy-2.png`。

### 4. 原生撤销

在 Chrome 文本框里执行一次系统/浏览器原生撤销，确认文本回到操作前的完整合成样本。

撤销后截图保存为 `artifacts/handy-3.png`。

### 5. 程序核对

在仓库根目录运行：

```bash
bun acceptance/check.ts
```

该检查只读本目录文件，确认页面无脚本、无剪贴板接口、无输入采集、无外联地址，并确认相对基线只有 `acceptance/` 下的交付文件有改动，包括 `package.json`、`vite.config.ts`、`public/` 和根配置。

## 证据分列

| 类别               | 本编码阶段                                   | 独立验收                             |
| ------------------ | -------------------------------------------- | ------------------------------------ |
| 页面证据           | 交付静态页、说明和 `bun acceptance/check.ts` | 离线反复打开、三阶段截图             |
| macOS 辅助功能实测 | 未测                                         | 选中中间段后实测，权限不足记实际结果 |
| Handy 产品端到端   | 未测                                         | 未纳入本页范围                       |

## 禁止事项

- 不访问剪贴板，不采集输入内容，不外联。
- 不读既有听写历史或默认用户配置。
- 不申请麦克风、辅助功能或其他系统权限。
- 不改产品功能，不改日常听写路径。
- 不把本页结果写成 Handy 产品已通过验收。
