# JayXTerm 技术栈与 Rust / GPU 渲染迁移可行性

> 这份历史调研基于迁移前的 Electron 版。当前分支的实现和构建方式见 [Rust 原生版说明](../rust-native/README.md)。

调研日期：2026-12-08。代码基线：`211777ee5947f241b79d836ccb872a4b09dbc107`，应用版本 `0.10.12`。已按本地工作规则同步 `origin/MagnificoChen` 和 `origin/main`。

范围：源代码、锁定依赖、已有验证记录，以及 Alacritty、WezTerm、xterm.js、Electron、Tauri 的官方文档和源码。下文把代码事实、工程判断和待验证收益分开。本次没有修改运行逻辑、安装候选终端或进行性能对比；工期是规划估算，性能提升没有实测结论。

## 1. 建议

**优先保留 Electron 和 xterm.js，为终端增加可回退的 WebGL 渲染；获得真实瓶颈数据后，再决定是否迁移 Rust。当前不建议直接全量重写或 fork Alacritty / WezTerm。**

依据是当前代码主动调用 `app.disableHardwareAcceleration()`，xterm 使用默认 DOM 渲染，依赖中没有 `@xterm/addon-webgl`。因此仍有一条改动范围很小的 GPU 路线尚未验证。[本地：`src/main.cjs:29–31`、`src/renderer.js:786–799`、`package.json`；外部：S1、S2]

Rust 和 GPU 是两个独立决策：Rust 可以承接 SSH、PTY、状态管理，WebGL 可以在现有 JavaScript 前端提供 GPU 绘制；采用 Rust 后端本身不会把终端变成 Alacritty，也不会消除 WebView。GPU 加速主要针对绘制，不能消除 SSH 网络往返、远端执行耗时，也不能自动消除解码、解析和 IPC 的开销。这是基于当前数据流的工程判断。

如果必须做原生 Rust 产品：需要自主设计图形工作台时，评估 `alacritty_terminal` 加自建界面；愿意接受 WezTerm 的产品结构和长期 fork 时，WezTerm 的标签、分屏、SSH、多窗口基础更接近本项目。两者都不是可直接替换 xterm.js 的完整嵌入式控件。[S4–S9]

## 2. 当前技术栈与实际迁移范围

版本取自 `package-lock.json`，不是把 `package.json` 中的范围当作实际安装版本。

| 层次 | 当前实现 | 主要位置与迁移影响 |
| --- | --- | --- |
| 桌面容器 | Electron 42.8.1；Node.js 项目要求 ≥22.12.0 | `src/main.cjs`、`windows.cjs`；窗口、菜单、剪贴板、系统集成、生命周期 |
| 工作台界面 | 原生 JavaScript ESM、HTML、CSS；未使用 React / Vue / TypeScript | `src/renderer.js`、`index.html`、`style.css`；Tauri 路线可保留大量界面代码 |
| 终端 | xterm.js 6.0.0；fit 0.11.0、search 0.16.0、serialize 0.14.0 | `renderer.js`；3000 行历史，搜索、标记、缓冲区和序列化接口已进入业务逻辑 |
| SSH / SFTP | Node `ssh2` 1.17.0，独立 fork 子进程 | `ssh-worker.cjs`、`transfers.cjs`、`sftp-task.cjs`；已有进程边界适合渐进替换 |
| 本地终端 | `node-pty` 1.1.0，Windows 使用 ConPTY | `local-terminals.cjs`、`local-shells.cjs`；Shell 发现、环境、尺寸、退出和背压 |
| 字符编码 | `iconv-lite` 0.7.3 | `codec.cjs`；UTF-8、GBK / CP936、GB2312 的双向及跨数据块转换 |
| 远程编辑器 | Monaco Editor 0.57.0，独立 Electron 窗口与按需资源 | `remote-editor.js`、`editor-windows.cjs`、`remote-text.cjs` |
| 配置与凭据 | JSON 文件、Electron `safeStorage` | `store.cjs`、`app-settings.cjs`、`password-vault.cjs`；密码、保护口令和已有加密数据需要迁移设计 |
| Windows 拖放 | C++ OLE 辅助进程 | `native/drag-out.cpp`、`local-drag.cjs`；真实文件拖出、取消、异步取数据 |
| macOS 拖放 | Objective-C++ 原生 Node 模块 | `native/finder-drag.mm`、`finder-drag.cjs`；迁移宿主后绑定需要重做或包装 |
| 构建与分发 | Vite 7.3.8、electron-builder 26.18.0 | Windows x64 NSIS / 便携包，macOS arm64 DMG；GitHub Actions 双平台验证 |

以 Git 跟踪文件中的换行数统计，业务 JS / MJS / CJS 共 38 文件、约 8,408 行；HTML / CSS 约 1,814 行；原生组件约 989 行；17 个测试文件约 1,673 行；38 个 scripts 文件约 5,166 行。后者包含构建和测试辅助脚本。这是含空行、注释的物理行数，不是工期公式，也不能把脚本文件数当作测试用例数。

项目的产品定位是 **SSH / SFTP 工作台**。用户价值还包括跨窗口保留连接与历史、四分屏文件空间、远端编辑保存冲突处理、密码候选、日志高亮、GBK、文件收藏、会话导入导出和系统拖放。只迁移终端字符绘制，不会完成整个产品迁移。[本地：`README.md`、上述模块]

当前核心数据流：

```mermaid
flowchart LR
    SSH[远端 SSH / SFTP] <--> W[Node SSH 子进程]
    W <-->|子进程 IPC；输出为 Base64| M[Electron 主进程]
    PTY[node-pty / 本机 Shell] <--> M
    M <-->|preload / Electron IPC| R[工作台渲染进程]
    R --> X[xterm 解析与缓冲区]
    X --> D[DOM 绘制；硬件加速关闭]
    M <--> E[独立 Monaco 编辑窗口]
    M <--> N[原生文件拖放组件]
```

## 3. 性能判断：已有证据与尚未证明的瓶颈

| 代码事实 | 能得出的判断 | 不能据此承诺的收益 |
| --- | --- | --- |
| 主进程无条件关闭硬件加速；xterm 默认创建 `DomRenderer` | GPU 路线值得先做受控对比 | 不能声称“Rust 比当前快 N 倍” |
| SSH 输出先转 Base64，前端 `atob` 后构造 `Uint8Array`，再 `term.write` | 高频输出存在编码、分配和跨进程传输优化候选 | Base64 载荷约 4/3 并不等于整体 CPU 能下降 1/3 |
| SSH 待确认量超过 256 KiB 暂停，低于 64 KiB 恢复；本地 PTY 有相似背压 | 已有防止无限堆积的机制；优化必须保留 ACK 语义 | 不能通过取消背压获得有意义的吞吐提升 |
| ACK 在 `term.write` 回调发出 | 代表解析已处理，不代表像素已经显示 [S3] | ACK 延迟和 `onWriteParsed` 都不能单独证明可见输入延迟 |
| 关键词高亮按动画帧扫描可见缓冲区并更新 decoration | 大量输出时有独立于绘制器的 JS 开销，应开关对比 | 不能预设此处必然是主瓶颈 |
| 预测回显为独立 DOM 覆盖层，密码候选位置按缓冲区和屏幕尺寸计算 | 换 WebGL 后有复用基础，但需验证字体、定位和层叠 | 不能认为更换渲染器后所有辅助功能自动正确 |
| 跨窗口移动采用冻结输出、排空写入、序列化历史、恢复和提交 / 回滚 | 原生终端迁移须重建等价状态交接，或改为共享会话模型 | 无法把新建终端窗口等同于无损移动连接 |
| 工作台窗口设置 `backgroundThrottling: false`，用于保证被遮挡窗口仍能完成状态交接 | 多窗口测试需同时观察后台 CPU 与空闲耗电 | 不能直接重新启用全局节流，否则可能阻塞依赖动画帧的交接和布局 |

定位入口：`src/ssh-worker.cjs:158`、`:242`；`src/renderer.js:1259`、`:1931`；`src/local-terminals.cjs:91`；`src/terminal-keywords.mjs:65`；`src/terminal-echo.mjs:30`；`src/windows.cjs:244`。

现有 `scripts/multiwindow-check.cjs` 明确说明，其回显计时止于界面接收事件，不包含终端绘制。`VERIFICATION.md` 中的预测回显记录也不等同于键盘到屏幕呈现的完整测量。600 KB 输出测试是流量控制与完整性验证。因此，目前没有足够证据断言性能主要受 JS、SSH、DOM 或 GPU 限制。

另一个具体成本是：**12 个界面检查脚本直接依赖 `.xterm-rows` 或 `.xterm-cursor`**，包括 `smoke`、`vim`、`readline`、`clipboard`、`multiwindow`、`font-picker`、`terminal-settings`、`local-terminal`、`quick-passwords`、`terminal-reconnect`、`terminal-assistance`、`terminal-echo`。WebGL 不再通过原有 DOM 行绘制文字，这些检查需要拆成终端缓冲区语义断言和实际图像 / 交互断言，不能简单删除后宣布兼容。[本地：对应 `scripts/*-check.cjs`；S1]

## 4. Alacritty 与 WezTerm 能复用到哪一层

| 维度 | Alacritty | WezTerm |
| --- | --- | --- |
| 定位 | Rust 编写的 OpenGL 终端；上游明确不提供标签和分屏 | Rust 编写的终端与 multiplexer，已有标签、分屏、多窗口、内置 SSH |
| GPU 路径 | OpenGL；官方最低要求 OpenGL ES 2.0，Windows 需要 ConPTY | 可选 OpenGL、WebGpu、Software；核查的文档默认是 OpenGL，不能把“支持 WebGPU”写成“默认 WebGPU” |
| 可复用内核 | `alacritty_terminal`：网格、终端状态、选择、解析等；非 Wasm 下还包含 tty 等模块 | `wezterm-term`：终端模型、解析、输入编码等；README 明确不含 GUI、不直接管理 PTY |
| GPU 控件能否直接导入 | 渲染器在 `alacritty/src/renderer`，与窗口、字体、事件循环分开于 terminal crate | GUI 在 `wezterm-gui` 应用内部，依赖字体、窗口、配置、mux、渲染状态等；不是 `wezterm-term` 附送的独立控件 |
| SSH / 本地 PTY | SSH / SFTP 工作台业务仍需建设 | 可考察 `wezterm-ssh`、`portable-pty`；仍需核查目标服务器和现有 SFTP 功能对等性 |
| 对本项目的贴合度 | 更适合作为自主终端内核的候选；周边产品需自行构建 | 更接近完整终端产品；fork 后仍需增加文件工作台和编辑器等功能 |
| 维护取舍 | 选择较窄内核依赖，可减少对上游整套 UI 的依赖；自建渲染和字体工作更多 | 复用功能较多，但跟随上游内部结构和合并改动的成本较高 |
| 上游许可证声明 | Apache-2.0 | 主项目 MIT；字体等附带资源另有许可证声明 |

证据：Alacritty 官方 README、两个 Cargo 包与渲染模块 [S4–S6]；WezTerm front_end、term README、GUI 源码与 SSH / PTY 包 [S7–S11]。上表中的产品适配与维护成本是据此作出的工程判断，不是上游对嵌入 API 稳定性的保证。

WezTerm 还有两个应区分的模式：普通 `wezterm ssh` 使用内置 SSH 客户端；通过远端 WezTerm multiplexer 保持会话的 SSH domain，需要远端安装兼容 WezTerm。JayXTerm 当前只依赖服务端 SSH / SFTP，不能把后者的远端部署条件悄悄加入现有用户环境。[S10]

本次核查 GitHub API：Alacritty 最新稳定 Release 为 `v0.17.0`，发布日期 2026-04-06；WezTerm 最新稳定 Release 为 `20240203-110809-5046fc22`，发布日期 2024-02-03。两者主干在 2026-12-06 都有提交，因此 WezTerm 稳定版间隔长不等同于项目停止开发。若采用主干能力，需要固定提交并承担自己的发布验证，不能把主干文档和旧稳定包混为同一版本。[S12、S13]

## 5. 路线的可行性与性价比

估算前提：熟悉本仓库且具备对应技术经验的工程师；保留当前 Windows x64 与 macOS arm64 功能；有目标设备与测试环境；包含必要回归和打包，未包含新增产品功能。1 人周为 5 个工作日，工作量不能简单除以人数得到交付周期。以下为数量级估算，PoC 后需重新估计，原生路线不确定性尤其大。

| 路线 | PoC 工作量 | 达到当前范围的可发布状态：总工作量，含 PoC | 主要收益 | 主要成本 / 约束 | 本项目性价比判断 |
| --- | --- | --- | --- | --- | --- |
| A. Electron + xterm WebGL | 3–5 人日 | 1–3 人周 | 有机会改善大输出、滚动、四分屏绘制；保留现有业务 | GPU 回退、字体和覆盖层检查、12 个 DOM 依赖测试的适配；Electron 体积仍在 | **最高，先做** |
| B. Electron + Rust 后台，保留 xterm WebGL | 1–2 人周 | 6–12 人周 | 将会话 / SSH / PTY 后台做成可独立复用模块；在被证明的后台热点上优化 | IPC、编码、认证、传输、取消、状态交接需重新实现；容器与绘制架构仍在 | **有条件适用**，先证明后台值得替换 |
| C. Tauri + Rust 后台 + xterm WebGL | 2–4 人周 | 12–20 人周 | 保留多数 Web 界面，可能降低自带运行时与部分驻留开销 | Electron API / Node 后台重建、原生拖放、凭据迁移、WebView 差异及离线分发 | **中等**，适合包体或容器内存成为明确指标时 |
| D. 自建 Rust 原生工作台 + `alacritty_terminal` + GPU UI | 3–6 人周 | 24–48 人周 | 自主控制终端状态、窗口与渲染；有更大的架构优化空间 | 终端渲染、中文 / IME、工作台、编辑器和平台集成；原生 GUI 的具体选型尚未验证 | **当前较低**，属于下一代产品建设 |
| E. fork WezTerm，增加 JayXTerm 功能 | 3–6 人周 | 20–40 人周 | 复用原生终端、分屏、mux、SSH 等基础 | 重建文件工作台 / 密码 UX / 编辑器；字体和内部依赖复杂；长期合并上游 | **当前较低**；接受其产品模型时比从零搭终端更合理 |
| F. Electron Web UI 中嵌入原生 GPU 子视图 | 3–6 人周 | 16–32 人周 | 保留 Web 工作台，同时探索原生终端面板 | 原生窗口与 WebView 的裁剪、焦点、IME、缩放、层叠、跨窗口移动；继续保留 Electron | **不作为首选**，组合复杂度高 |

这些不是外包报价，也不是“已经证明有这些性能收益”。若内部完全成本为每人周 C，则路线 A 的初次人力约为 `1–3 × C`，D 约为 `24–48 × C`，还需分别考虑维护与验证设备成本；无需引入未经确认的市场工资来比较数量级。

若真正需求只是“从会话列表打开一个外部高性能终端”，独立启动 Alacritty / WezTerm 的集成可以单独评估，成本远低于完整迁移。但这会改变产品边界，无法自然保留同窗口文件面板、密码候选、会话交接和编辑器联动，不能按等价迁移计价。

### 路线 A：收益最先可验证

1. 在应用启动、`ready` 之前读取渲染模式，按模式决定是否关闭硬件加速。Electron 的该开关只能在 ready 前设置，产品上应明确需要重启；本次没有修改设置。[S2]
2. 在 `term.open()` 后加载匹配 xterm 6.0 的 WebGL addon。`6.0.0` 标签中的 addon 版本为 `0.19.0`，本次 npm metadata 核查也是该版本；实施时固定版本和锁文件再验收。[S1]
3. 保留 DOM 渲染路径，处理 WebGL 初始化失败、context loss 和 GPU 进程故障后的恢复。addon 的 `onContextLoss` 与 dispose 恢复默认渲染器提供基础，但整个应用级恢复仍需实现和验证。[S1、S2]
4. GPU 选择建议设计为“自动 / 软件”或等价简单选项；启动诊断记录实际图形后端。成功创建 WebGL canvas 并不能单独证明正在用硬件 GPU。用 Electron GPU 信息核查，并在 RDP、VM、旧驱动和休眠恢复场景测试。[S2]
5. 只为可见或近期使用的终端保留必要渲染资源，设计隐藏标签与销毁的资源生命周期；验证大量标签、多窗口下的上下文和字体缓存开销，不假定每个标签的 GPU 资源可无限增长。

需要保留现有软件路径的依据包括项目当前软件渲染基线，以及 WezTerm 官方自身也提供 Software、并在检测到 Windows Remote Desktop 时自动选它。不能将 GPU 路径作为所有部署环境的唯一要求。[本地：`README.md`、`main.cjs`；S7]

### 路线 B / C：Rust 可以渐进引入

当前 `ssh-worker.cjs` 已经是独立进程，可先定义与实现脱钩的消息协议：`connect/input/resize/data/ack/freeze/thaw/disconnect` 及文件操作请求、取消、错误和进度事件；保留连接 ID、窗口归属、顺序与背压约束。现有窗口启用了 sandbox、contextIsolation，并关闭 nodeIntegration；迁移时也需保留前端与系统能力之间的权限边界。Rust sidecar 可先实现很小的功能切片，再逐项对齐。它是比原生视图嵌入更清晰的迁移边界。[本地：`main.cjs`、`ssh-worker.cjs`、`windows.cjs`]

若只替换后台，不能期望终端 DOM 或 WebGL 的绘制开销因此消失；若当前后台未成为瓶颈，初期价值主要是架构复用和后续脱离 Node 的准备。现有 `ssh2`、`node-pty` 的能力不能因 Rust 语言选择自动获得，候选库仍需要以实际服务器、PTY 和传输测试验证。[S9、S11]

Tauri 使用 Rust 宿主与系统 WebView，Windows 上仍是基于 Chromium 的 WebView2，macOS 上是 WKWebView。它可以复用工作台和 Monaco，但要适配 IPC、菜单、文件操作、字体枚举、拖放、系统凭据及 Web 平台差异；并不意味着去掉浏览器式渲染或获得原生 wgpu 终端。[S14、S15]

本项目强调内网与便携使用，因此不要用“几 MB 的 Tauri 壳”与完整 Electron 安装包直接比较。Tauri 的 WebView2 离线安装或固定运行时会增加分发体积；官方文档给出的约 127 MB / 180 MB 是各自方案的示例增加量，不是本项目测量，也不是未来版本恒定值。应以“目标机器已有运行时”和“完全离线完整交付”分别比较。[S16]

若为了保留 Node 模块而随 Tauri 附带 Node sidecar，这可作为过渡方案，但必须把该运行时及进程内存计入成本，不能同时承诺彻底去除 Node。

### 路线 D / E：哪些功能一定要列入迁移计划

| 功能 | 必须保持的行为或验证事项 |
| --- | --- |
| 编码与终端协议 | UTF-8 / GBK / GB2312 跨块转换；ANSI、OSC 7、alt screen、bracketed paste、resize 和回流 |
| 中文与字体 | 输入法候选位置、中英混排、宽字符、组合字符、emoji、字体回退、125% / 150% / 200% 缩放和跨显示器 |
| 多窗口交接 | 连接不重建、输出不丢失或重复、历史 / 视口 / 编码 / 目录导航恢复、失败回滚及归属校验 |
| 辅助功能 | 搜索 / 关键词高亮 / 密码提示对缓冲区的依赖；预测回显与真实输出隔离；剪贴板和快捷键一致性 |
| SSH 与文件传输 | 首次指纹确认、指纹变化告警并要求重新确认、私钥和口令、流量控制、取消与无进度超时、跨连接中继和路径行为 |
| 远程编辑器 | Monaco 需要 WebView 或独立宿主；完全原生替代需另建编辑体验，不能把“文本框能保存”算等价 |
| 凭据升级 | `safeStorage` 的既有密文不保证被新的系统凭据库直接读取；通过旧版可解密路径设计一次性升级或要求重新输入，避免明文落盘 |
| 原生拖放 | Windows OLE 消息泵与异步数据提供、Esc 取消、资源管理器交互；macOS Finder 绑定与生命周期 |
| 发行与维护 | 双平台 CI、崩溃诊断、依赖升级、许可证声明、回滚与数据向后兼容 |

这些要求直接来自当前功能和历史修复，而不是通用“重写风险”清单。例如 `VERIFICATION.md` 已记录 Windows OLE 线程等待 SSH 时导致消息泵阻塞的修复；更换语言不能代替这类行为验证。GPU 发生在客户端，采用 Rust / GPU 不要求被连接的 Ubuntu / 旧 Linux 服务器具备 GPU。

Alacritty 的上游声明是 Apache-2.0，WezTerm 是 MIT；JayXTerm 当前 MIT。分发时需要保留所采用代码及相关依赖 / 字体的实际许可证声明，不能只看最上层仓库名称决定整个安装包的许可信息。[本地：`LICENSE`；S4、S17]

## 6. 建议的验证方案和投资门槛

**第一阶段：先建立同条件基线，再做 WebGL PoC，预算 3–5 人日。**

比较三组能识别原因的变体：A0 当前软件 + DOM；A1 Electron 硬件加速开启 + DOM；A2 硬件加速开启 + xterm WebGL。Alacritty、WezTerm 可作为原生终端参考组，但需记录其实际渲染后端，且仅比较功能交集，不能把缺少 SFTP / 编辑器的进程与完整工作台当作等价产品。所有组记录版本、OS、GPU / 驱动、窗口尺寸、DPI、字体、历史容量和电源策略。

| 场景 | 测量与控制 |
| --- | --- |
| 单终端和四分屏持续输出 | 相同输出数据集、尺寸与速率；ASCII、中文、ANSI 彩色日志分别测；记录吞吐、输出积压、掉帧和完整性 |
| 输入交互 | 本地 PTY / 回环 SSH 及注入 50 / 150 / 350 ms 延迟；预测回显分别开关；区分首次可见预览和远端确认 |
| 多会话 | 1、4、16 个会话；16 个标签并非 16 个同时可见分屏；增加隐藏标签、四个窗口，区分空闲与持续输出 |
| 业务并发 | 输出同时执行 SFTP 和打开 Monaco；高亮 / 搜索分别开启与关闭，避免把功能差异算成引擎差异 |
| 长时间与异常 | 休眠 / 唤醒、RDP 重连、GPU context loss、重复开关标签、跨窗口移动及软件回退 |
| 包体和资源 | 冷 / 热启动分开；统计整个进程树的 CPU 与明确口径的内存，单独记录 GPU 内存；安装包、解包体积、共享运行时分别报告 |

每个关键场景建议至少重复 5 轮；持续输出每轮至少 30 秒，交互每轮至少 200 个输入样本，记录中位数和 p95，并固定预热与持续时间。输入延迟要关联输入事件、解析、渲染提交和画面呈现；可用 Chromium 跟踪分析，严格键盘到屏幕测量可采用同步视频 / 高速摄影。不要用 `requestAnimationFrame`、`term.write` 回调或 IPC 接收时刻代替实际屏幕呈现。

以下是**建议的决策门槛，不是已经达到的性能指标**：

- 在业务功能等价时，主要痛点场景 CPU 降低约 25%，或 p95 可见输入 / 帧时间改善约 30%，可作为继续产品化 WebGL 的投入依据；如果原本已流畅，应更看重资源与稳定性。
- 软件回退、中文 / IME、四分屏、跨窗口、拖放和远程编辑不得出现功能回归；同时观察 GPU 内存和空闲耗电是否抵消收益。
- WebGL 已满足用户体验与资源预算时，在此停止迁移。只有记录到后台 CPU、IPC 或内存问题，再排路线 B。
- WebGL 后仍不满足明确的内存 / 包体 / 延迟预算，再做 Tauri 或原生 Rust 切片；建议要求代表性瓶颈指标有至少约 2 倍改善潜力，或存在现架构无法实现的关键需求，才承担数十人周重建。

这些阈值可按目标设备和用户价值调整。也应允许 PoC 得出“不值得开启 GPU”或“只在部分设备自动启用”的结论。

**第二阶段：若 A2 有收益，完成 1–3 人周范围内的产品化。** 做启动配置、回退和诊断、渲染资源管理，改造受影响的界面测试，并执行现有 Windows / macOS 验收。在这之前，不同时更换 SSH 库、容器与终端模型，以便量化每一项改动的效果。

**第三阶段：按测量决定 Rust 边界。** 后台瓶颈选择小范围 Rust sidecar；容器资源或分发瓶颈选择 Tauri；明确建设下一代原生终端产品时才立项 D / E。保留既有测试场景作为行为规格，但原生 UI 不可能原样运行 Electron DOM 测试。

## 7. 本次结论的边界

- 已确认架构、锁定依赖、渲染开关、流量控制、特性耦合、测试对 DOM 的依赖，以及上游组件边界。
- 未实际构建 Alacritty / WezTerm / Tauri 原型，也未测试其对现有内网服务器、密码库、中文输入法及拖放的兼容性。
- 未提供“省多少 MB”“快多少倍”的项目实测承诺；当前历史验证数据不足以支持这类结论。
- 工作量估算用于路线筛选；UI 保真要求、原生 GUI 选型、目标显卡与远程桌面比例可能显著改变估算。

## 8. 可复核的官方来源

均于 2026-12-08 直接读取官方仓库、官方文档源文件或官方发布 API。为区分稳定版和开发主干，相关源码固定到本次核查提交：Alacritty `966f93a352aefc06ab26de9f34a5e85ab0e77a8a`；WezTerm `c2c5f3edfa21106c9f2a96d7da6bacf5f214f165`；Tauri 文档 `b70289db0aa2d108ac1f905ce20c7a3a7dd59721`。URL 使用代码格式，便于复制复核。

- **S1 — xterm 6.0.0 的 WebGL addon、版本与恢复机制**：`https://github.com/xtermjs/xterm.js/blob/6.0.0/addons/addon-webgl/README.md`；同目录 `package.json`、`src/WebglAddon.ts`、`src/WebglRenderer.ts`；npm metadata：`https://registry.npmjs.org/@xterm%2faddon-webgl/latest`。默认 DOM 实现亦核对了本机 `node_modules/@xterm/xterm/src/browser/CoreBrowserTerminal.ts`。
- **S2 — Electron 42.8.1 app API**：`https://github.com/electron/electron/blob/v42.8.1/docs/api/app.md`，核查硬件加速设置时机、GPU 状态和进程事件。
- **S3 — xterm write / onWriteParsed 时序**：`https://github.com/xtermjs/xterm.js/blob/6.0.0/typings/xterm.d.ts`。
- **S4 — Alacritty 定位、功能边界、平台要求与许可证声明**：`https://github.com/alacritty/alacritty/blob/v0.17.0/README.md`。
- **S5 — Alacritty 内核边界**：`https://github.com/alacritty/alacritty/blob/966f93a352aefc06ab26de9f34a5e85ab0e77a8a/alacritty_terminal/Cargo.toml`；同目录 `src/lib.rs`。
- **S6 — Alacritty 窗口 / 字体 / 渲染依赖**：`https://github.com/alacritty/alacritty/blob/966f93a352aefc06ab26de9f34a5e85ab0e77a8a/alacritty/Cargo.toml`；同目录 `src/renderer/mod.rs`。
- **S7 — WezTerm 渲染后端与 RDP 行为**：`https://github.com/wezterm/wezterm/blob/c2c5f3edfa21106c9f2a96d7da6bacf5f214f165/docs/config/lua/config/front_end.md`。
- **S8 — WezTerm 终端内核边界**：`https://github.com/wezterm/wezterm/blob/c2c5f3edfa21106c9f2a96d7da6bacf5f214f165/term/README.md`。
- **S9 — WezTerm GUI 和 SSH 组件依赖**：`https://github.com/wezterm/wezterm/blob/c2c5f3edfa21106c9f2a96d7da6bacf5f214f165/wezterm-gui/Cargo.toml`；同目录 `src/main.rs`；仓库 `wezterm-ssh/Cargo.toml`。
- **S10 — WezTerm SSH 与 multiplexer**：`https://github.com/wezterm/wezterm/blob/c2c5f3edfa21106c9f2a96d7da6bacf5f214f165/docs/ssh.md`；同目录 `multiplexing.md`。
- **S11 — portable-pty**：`https://github.com/wezterm/wezterm/blob/c2c5f3edfa21106c9f2a96d7da6bacf5f214f165/pty/src/lib.rs`；同目录上级 `Cargo.toml`。
- **S12 — Alacritty 发布与主干核查**：`https://api.github.com/repos/alacritty/alacritty/releases/latest`；`https://api.github.com/repos/alacritty/alacritty/commits?per_page=1`。本次返回稳定版 `v0.17.0`，主干时间 `2026-12-06T22:37:45Z`；API 结果会随未来发布变化。
- **S13 — WezTerm 发布与主干核查**：`https://api.github.com/repos/wezterm/wezterm/releases/latest`；`https://api.github.com/repos/wezterm/wezterm/commits?per_page=1`。本次返回稳定版 `20240203-110809-5046fc22`，主干时间 `2026-12-06T14:56:56Z`；API 结果会随未来发布变化。
- **S14 — Tauri 架构与进程模型**：`https://github.com/tauri-apps/tauri-docs/blob/b70289db0aa2d108ac1f905ce20c7a3a7dd59721/src/content/docs/concept/architecture.mdx`；同目录 `process-model.md`。
- **S15 — Tauri WebView 平台差异**：`https://github.com/tauri-apps/tauri-docs/blob/b70289db0aa2d108ac1f905ce20c7a3a7dd59721/src/content/docs/reference/webview-versions.md`。
- **S16 — Tauri Windows 离线分发**：`https://github.com/tauri-apps/tauri-docs/blob/b70289db0aa2d108ac1f905ce20c7a3a7dd59721/src/content/docs/distribute/windows-installer.mdx`。
- **S17 — WezTerm 许可证与字体声明**：`https://github.com/wezterm/wezterm/blob/c2c5f3edfa21106c9f2a96d7da6bacf5f214f165/LICENSE.md`。
