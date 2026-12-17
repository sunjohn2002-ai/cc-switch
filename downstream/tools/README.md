# 右栏那几张截图是怎么来的 / How the rail screenshots were made

> **那五张图拍于还有第五态的时候。** D-9 拆掉总开关之后右栏只剩**四态**（DEV-PLAN §13.21），
> `state-1..5` 里那张「关闭态」现在界面上已经不存在了——图留着当历史证据，别再照着它验界面。

这些脚本只为一件事服务：把右栏的五个状态**在真窗口里**跑一遍并留下图。
jsdom 里的 21 条组件测试证不了像素，也证不出一句中文文案会不会和另一句撞成同一句话
（真撞过一次，见 [DEV-PLAN §13.14](../DEV-PLAN.md)）。第 5 节是同一套跑法的第二个用途：
**让 dev 读到你真实库里那些供应商**（拿副本读，不拿真库读）。

截图本身在 [`../screenshots/`](../screenshots/)。**注意版本**：`main-claude-with-rail.png` 按当前布局重拍过（右栏在页头下面）；`state-1..5` 那五张拍于挂载点修正之前，图里右栏还压着页头那一行（[DEV-PLAN §13.15](../DEV-PLAN.md)）。


**2026-12-17 又补了三张**（这一次跑的是 `com.ccswitch.desktop.dev` 那份 dev 库，中栏只有一条测试用的 Demo Vendor）：`d10-card-menu-unassign.png` = 投影卡那颗 ⋯ 里底部说的是「收回 / 凭据仍留在池里」，不是红色的删除；`d12-add-with-template.png` = "添加到池"里上游那台厂商模板机原样在（全部 117 / 模型厂商 20 / 第三方平台 82 …）；`d12-edit-no-template.png` = 同一扇门编辑时没有模板机，回填好的上游表单直接摆出来（D-12 那条决定的实测图）。三张里 Key 都是遮罩的，地址是 RFC5737 的 `192.0.2.10`，没有真凭据（A-5）。

**D-14 之后又补了两张**（同一天晚些时候，跑的是 D-13 / D-14 落地后的那一版）：`d14-rail-same-on-another-agent.png` = 选中 Codex 时右栏与选中 Claude Code 时**一模一样**（同一行、同一个持有者徽标、同一句计数），而中栏换了 agent 自己的列表；`d14-assign-menu-with-reasons.png` = 「指派给…」菜单里点不动的那几家**带着理由留着**（"这个 agent 的能力还没登记" / "本地路由器转不了这一对协议"），已经持有的 Claude Code 不在候选里。


> **历史图**：D-16 之后「指派」不再弹列表（它一键给左栏当前选中的 agent），所以 `d14-assign-menu-with-reasons.png` 里那颗菜单已经不存在了。留着是当"它曾经长这样"的证据，和五态那批一样。


**D-15 之后又补了一张**：`d15-original-edit-page.png` = 池条目那一行的笔现在开的是**原版整页**（标题「编辑 DeepSeek · Claude Code」、返回键、取消 / 保存），预填的是 `pool_translate` 回填的那份（名称 / 官网 / Key / 请求地址 / 高级选项），而提交换成我们的解码入池。添加页同理开原版整页，区别只在提交；真机上已经用它在 dev 库里建出一条只进池、不落中栏的条目（`provider_pool` 多一行、`providers` 没有多一行）。

Windows 专用（PowerShell + UI Automation），不参与 CI，也不进构建产物。


## 0. 另一种"读真库"：数一数今天到底能收几家（`measure-provider-coverage.py`）

截图那套跑的是**界面**；这一支跑的是**数据**：把 `~/.cc-switch/cc-switch.db` 的
`providers` 逐行按读取器的规则过一遍，只打印**计数与理由码**。它回答的是一个只有真库
能回答的问题——"我这台机器上那些供应商，今天能收进池几条？收不了的每一行是因为什么？"
（读码问不出来，夹具也只能反映我们想象过的形状。）

```bash
# 只读真库：复制到临时目录再打开副本，跑完删掉；不参与 CI，也不进构建产物
PYTHONIOENCODING=utf-8 python -I downstream/tools/measure-provider-coverage.py
```

**输出里没有任何 Key / URL / 供应商名**（A-5）：长这样
`claude url no-key -> 2`、`claude.ANTHROPIC_API_KEY -> KEY_SHAPE_NOT_PORTABLE`、
`TOTAL rows=32 adoptable=11 refused=18 (+3 official)`。第一次跑出来的数与它改了什么，
写在 [DEV-PLAN §13.19](../DEV-PLAN.md)。

一条要紧的 caveat：**这是对读取器规则的 Python 镜像，不是读取器本身。**它逐条对齐
`ClaudeProjection::of` 留下的那几个 env 变量名、`extract_codex_api_key`
（`auth.OPENAI_API_KEY` 优先）与 `extract_codex_base_url`（只读**活动的**
`[model_providers.<active>]`）。规则与 Rust 侧漂移时以 Rust 侧为准并回来改这里；
界面上真正权威的那份数永远是 `pool_inventory` 报的。

## 1. 先把应用安全地跑起来

```bash
# Rust 是装在用户目录的（PATH 未改），所以每条 cargo 都要带这个前缀
export PATH="$HOME/.cargo/bin:$PATH"

# 上游自己留的隔离口子：拦住 get_home_dir()，也就是 cc-switch.db 与
# ~/.claude / ~/.codex / ~/.gemini 那些生效文件（CONTRIBUTING.md 也是这条）
mkdir -p "$TEMP/ccswitch-devhome"

pnpm tauri dev --config "$TEMP/ccswitch-devhome/dev.conf.json"
```

`--config` 那份 fragment 只干一件事——换一个 app identifier：

```json
{ "identifier": "com.ccswitch.desktop.dev", "productName": "CC Switch Dev" }
```

**为什么必须换**：上游无条件注册了 `tauri_plugin_single_instance`
（[`../../src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs) 里搜 `single_instance`），
锁名取自 bundle identifier。桌面上装着并在跑的 CC Switch 持着 `com.ccswitch.desktop`
那把锁，第二个实例递完参数就自我退出（**退出码还是 0**，看起来像"跑起来了又安静死了"）。
换个 identifier 就有自己的锁，**不用去动别人正在用的那个应用**。

**但窗口标题不会跟着变**：标题取自 `tauri.conf.json` 的 `window.title`（"CC Switch"），
fragment 里的 `productName` 只管打包产物名。所以别拿标题区分两个实例——拿数据目录
区分（`Get-Process cc-switch | Select Id,MainWindowTitle`，再对照
`CC_SWITCH_TEST_HOME`）。

窗口被关掉不等于应用退出：上游会缩进托盘，`MainWindowTitle` 变成
`com.ccswitch.desktop<…>-siw`（那是单实例插件的隐藏窗口）。这时候
`shot.ps1` 会报"找不到窗口"。要把它唤回来，用**同一个 identifier** 再跑一次那个
exe——第二个进程递完参数就退出，正在跑的那个实例会重建主窗口：

```bash
CC_SWITCH_TEST_HOME="$TEMP/ccswitch-devhome" \
  ./src-tauri/target/debug/cc-switch.exe   # 只为唤窗，立刻退出
```

副作用也写在这：递参数那一下会让**正在运行的那个实例**重建/前置它的主窗口——那是
上游 `handle_second_instance` 的行为。第一次跑之前先知道这件事，免得以为见了鬼。

## 1b. 端口 3000 被占了怎么办（2026-12-17 实测）

`pnpm tauri dev` 的 `beforeDevCommand` 起 vite，而 vite 写死 `strictPort: 3000`。这台机器上
**Docker Desktop 的 `com.docker.backend.exe` 正在 LISTENING :3000**（某个容器的发布端口），
于是 dev 直接红：`Error: Port 3000 is already in use` → `beforeDevCommand terminated with a
non-zero status code`。**别去动 Docker**，把 vite 挪窝就行——fragment 里多写两个键，vite 自己起：

```bash
# fragment（%TEMP%/ccswitch-devhome/dev.conf.json）
{ "identifier": "com.ccswitch.desktop.dev", "productName": "CC Switch Dev",
  "build": { "devUrl": "http://localhost:3123", "beforeDevCommand": "echo skip" } }

pnpm dev:renderer --port 3123 --strictPort          # 终端 A
PATH="$HOME/.cargo/bin:$PATH" CC_SWITCH_TEST_HOME="$TEMP/ccswitch-devhome"   pnpm tauri dev --config "$TEMP/ccswitch-devhome/dev.conf.json"   # 终端 B
```

`beforeDevCommand` 填 `echo skip` 而不是删掉：这个键是字符串，空串会被当成一条真命令去跑。
仓库里的 `vite.config.ts` 与 `tauri.conf.json` 因此一个字没改——挪端口只活在这份临时 fragment 里。

**驱动界面**：`uia.ps1 -InvokeName` 走 Toggle/Invoke/SelectionItem 三种 pattern，够用在上游那颗
总开关上，但 **Radix 的下拉触发器（卡片那颗 ⋯）没有 InvokePattern**，菜单项也只在打开后进了
可访问性树。要看菜单就得真点一下：按 `BoundingRectangle` 中心 `SetCursorPos` + `mouse_event`
（先 `SetForegroundWindow`，不然点到别的窗口上），关掉模态框用 `keybd_event(VK_ESCAPE)`。
`-InvokeName` 传中文时，**.ps1 文件要存成带 BOM 的 UTF-8** 再 `powershell -File`，
从命令行直接传中文参数会被控制台代码页吃掉（表现为 `NOT FOUND`，其实是名字被换了字节）。

## 2. 截图：`shot.ps1`

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File shot.ps1 -Out s1-off.png
powershell -NoProfile -ExecutionPolicy Bypass -File crop.ps1 -In s1-off.png -Out crop-s1.png
```

两个坑，都踩过：

1. **DPI**。PowerShell 默认是 DPI-unaware，`GetWindowRect` 返回的是虚拟化的 96-dpi
   坐标；在 150% 缩放的屏上截出来只有窗口左上那 2/3，**右栏正好被切掉**——第一反应
   会以为是布局坏了。`shot.ps1` 开头调 `SetProcessDPIAware()`，截到的是真实 1672×988。
   判断"到底有没有渲染"别看截图，看 `rect.ps1`：它打印 UIA 的元素矩形，能区分
   "没渲染"与"渲染在你没截到的地方"。
2. **`PrintWindow` 的 flag** 要带 `PW_RENDERFULLCONTENT`(2)，WebView2 才画全。

`crop.ps1` 只裁右边 560 物理像素：留下中栏的右边缘，因为要审的正是"右栏会不会跟现有
布局打架"。裁出来的最左边那个 `×` 是**窗口的关闭键**，不是界面里的东西。

## 3. 点它：`uia.ps1`

```powershell
-File uia.ps1 -InvokeName "启用 Provider"   # 按 accessible name 正则点
-File uia.ps1 -SetName "Base URL" -SetValue "https://192.0.2.10"
-File uia.ps1 -Dump dump.txt                # 把可点元素全倒出来看
```

三条经验：

- **Radix 的 `Switch` 只支持 `TogglePattern`，不支持 `InvokePattern`**——`Invoke()`
  会抛"不支持的模式"。脚本按 Toggle → Invoke → SelectionItem 依次试。
- **accessible name 起得不对称，自动化会替用户发现**：开关开着的标签曾是"关闭"，
  跟对话框的关闭键撞在一起，一次 `^关闭$` 就把刚启用的池又关了。现在两边都叫
  "启用 / 禁用 Provider 池"（截图重拍时才顺手改的）。
- **控制台会把中文打成乱码**（代码页），所以每条结果同时以 UTF-8 追加写进
  `uia.log`——判断有没有点到，读那个文件，别读终端。

假数据一律用文档保留地址：`https://192.0.2.10`、`sk-****fake-not-a-real-key`（A-5）。

## 4. drift 那张是怎么来的

`drift` 需要"投影行被人手改过"。今天界面里没有编辑入口（T-36），所以从库里改：

```bash
sqlite3 "$TEMP/ccswitch-devhome/.cc-switch/cc-switch.db" \
  "UPDATE providers SET settings_config = replace(settings_config,
     '\"ANTHROPIC_MODEL\":\"claude-sonnet-4-20250514\"',
     '\"ANTHROPIC_MODEL\":\"hand-edited-by-user\"')
   WHERE id = '<那一行 pool-… 的 id>';"
```

然后在界面上**收回再指派**。画出来就是 `state-5-drift.png`：标题行说
"1 条池条目存在手改的副本，没有被覆盖。"，行上是 ⚠ 与那句"两个出口都还没做"。

关键的断言不在图里，在库里——再来一次这个 UPDATE 之前的检查：

```bash
sqlite3 … "SELECT instr(settings_config,'hand-edited-by-user')>0 FROM providers WHERE id=…;"
# 1  → 我们真的没有覆盖用户的手改（AC"漂移项字节不变"，这次是在真应用上看见的）
```

## 5. 想看见"原版填过的那些供应商"：把库拷一份给 dev

第 1 节那样跑起来是**一个空库**——`CC_SWITCH_TEST_HOME` 拦住了 `get_home_dir()`，
所以 dev 看不见你真实 `~/.cc-switch/cc-switch.db` 里的东西。这不是 bug，是隔离；
代价是"fork 读不读得出原版填的 provider"这种问题在临时 home 里永远看不出来。

要看见就把**副本**给它（DEV-PLAN §4.11 的 S1 就是这么证的）：

```bash
# 1) 拿一份一致的副本。最稳的是应用自己做的备份（设置 → 数据库备份，
#    落在 ~/.cc-switch/backups/cc-switch.db.*-backup-*.db）；
#    或者直接拷也行，但要先退出原版，否则 WAL 可能拷出撕裂的一刻
mkdir -p "$TEMP/ccswitch-realhome/.cc-switch"
cp "$(ls -t "$HOME/.cc-switch/backups"/cc-switch.db.*-backup-*.db | head -1)" \
   "$TEMP/ccswitch-realhome/.cc-switch/cc-switch.db"

# 2) 用这份副本起 dev（identifier 照旧换，避免撞实例锁）
PATH="$HOME/.cargo/bin:$PATH" CC_SWITCH_TEST_HOME="$TEMP/ccswitch-realhome" pnpm dev
```

三个要说清的：

- **绝对不要 `CC_SWITCH_TEST_HOME="$HOME"`** —— 那等于让 dev 直接写你的真库。
- 这一趟既不改库也不改你正在用的 agent 配置：`CC_SWITCH_TEST_HOME` 同时拦住
  `~/.claude` / `~/.codex` / `~/.gemini` 那些生效文件，所以开池、指派、投影都只落在这份副本里。
- 你会看见的正是 §4.11 那句话：**同一张 `providers` 表，fork 原样读得出来**，中栏就是原版
  填的那些；而右栏对它们一条都不显示——只有 id 以 `pool-` 开头的行归池管。想让它们进池是
  收拢进来才是 T-44..T-46 的活（读出来 → 预览 → 勾选），**那颗按钮今天有了**：池空着的时候是空态卡片上
  那颗「收拢…」，池非空的时候是池头那条常驻次级链接（同一屏不摆两个入口）。预览里默认一条不勾、Key 只到尾四位。

## 6. 收尾

临时 home 里留下的都是一个演示条目 + 假 Key，直接删掉那个目录即可；
真实 `~/.cc-switch/` 全程没被碰过（跑之前跑之后各看一眼 mtime 就能自己验）。
