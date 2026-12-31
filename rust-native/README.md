# JayXTerm Rust 原生版

Rust 原生 SSH / SFTP 工作台，界面使用 egui / wgpu，终端使用 Alacritty 的 ANSI/VT 内核。Windows 直接调用原生图形后端，不包含 Electron、WebView 或 xterm.js；Windows 系统拖出复用项目现有的 C++ OLE 助手。

## 直接运行

解压 `JayXTerm-Rust-0.1.0-windows-x64.zip`，双击 `JayXTerm.exe`。请把 `jayxterm-drag.exe` 和随包的 `vcruntime*.dll` 保留在同一目录。运行不需要 Rust、Node.js、Python、Perl 或 Visual Studio。

第一版交付和本机验证平台是 Windows x64。首次连接必须确认 SSH 主机指纹；密码保存在 Windows 凭据管理器中。

## 已迁移的工作流程

| 范围 | 原生实现 |
| --- | --- |
| 连接 | SSH 密码、OpenSSH/PEM 私钥、SSH Agent；连接测试、SHA-256 指纹确认、断线重连、复制会话与目录 |
| 终端 | 本地 PTY、最多四分屏、多原生窗口、标签移动保持连接和历史、UTF-8/GBK/GB2312、宽字符、ANSI 色彩、全屏程序、鼠标报告、IME、滚动历史、搜索与关键词高亮、剪贴板、预测回显 |
| 会话 | 分组、搜索、编辑、导入预览、重复会话跳过/更新名称与分组/保留两条、Xshell `.xsh` / `.xts`、OpenSSH 配置与旧版 JayXTerm 会话导入、无密码 OpenSSH 导出 |
| 密钥与密码 | Rust 生成 Ed25519/RSA-4096、加密私钥、限制文件权限、不覆盖已有文件、复制公钥、系统凭据库、快捷密码本、密码提示候选、可选的加密密码历史 |
| SFTP | 独立后台连接、导航、收藏、文件空间、上传下载文件与目录、空目录、中文名称、跨会话复制、重命名、新建目录、删除确认、传输进度与取消、本地拖入和 Windows 原生拖出 |
| 远程编辑 | 独立原生编辑窗口、语法高亮、查找跳转、全部替换、UTF-8/GBK、保存冲突检测、明确覆盖、未保存关闭确认 |
| 设置 | 界面颜色、终端字体及中文字体、字号、历史行数、默认 Shell、默认编码、可配置快捷键、终端辅助功能开关 |

左侧连接树支持按名称、主机、用户名和分组搜索。用 `/` 分隔多级分组。双击会话或点击右侧箭头即可连接，搜索框旁的加号可新建会话。首次连上 SSH 后，左侧自动显示「文件」。手动切回「连接」后，可以连续打开多台服务器。点击左下角箭头收起侧栏，点击竖向标签展开。拖动右边缘可调宽，双击边缘恢复默认宽度。

在「文件」树中，点击箭头展开或收起目录，点击目录名切换当前路径，双击文件打开编辑器。各终端分别保留目录位置和展开状态。点击路径可直接编辑，右上角的上传菜单还提供新建目录和同步 SSH 目录。需要平铺查看当前目录时，可打开「文件空间」。

在「文件」或「文件空间」中，点击路径栏右侧的 ★ 可打开主目录、根目录和收藏列表。用文件列表上方的「固定」收藏当前目录，点击「已固定」取消收藏。菜单中的铅笔可改名，叉号可取消固定。路径栏上方的上传菜单可选择文件或目录。点击文件行右侧带底线的向下箭头可下载文件或整个目录。

常用快捷键：`Ctrl+Shift+T` 打开本地终端、`Ctrl+Shift+N` 新窗口、`Ctrl+Tab` / `Ctrl+Shift+Tab` 切换标签、`Ctrl+Alt+Right` 切换窗口、`Ctrl+Shift+F` 搜索终端。编辑器使用 `Ctrl+S` 保存。可以在设置中修改或禁用。

Windows 拖出：按住文件行末尾的六点拖拽手柄并拖到资源管理器或桌面。文件名拖动用于应用内的跨分屏、跨窗口复制；标签右键菜单也能跨窗口移动。文件内容在目标接受放置后下载，取消或失败会清理本次暂存文件。

## 配置与旧版迁移

原生版使用独立的 `JayXTermRust` 配置目录，实际路径显示在设置中。不会覆盖 Electron 版的数据。可使用 `JayXTerm.exe --profile D:\path\to\profile` 指定独立配置；同一配置只允许一个进程使用，多窗口请从工作台创建。

在「工作台 → 导入会话」中选择旧版 `sessions.json`、OpenSSH config 或 Xshell 备份，检查预览后导入。旧版加密密码和私钥口令需要重新输入；私钥文件只保留路径引用，不自动复制。

凭据通过操作系统凭据库保存，不进入导出的 OpenSSH 配置。删除会话不删除私钥。密码历史默认关闭，与会话密码和快捷密码本分别管理。

## 兼容边界

- OpenSSH 导入接受明确的单个 Host 别名和单个 IdentityFile。通配 Host、Include、Match、ProxyJump/ProxyCommand 和 SSH 证书配置需要先展开/简化；跳板机、MFA 和 Agent 转发尚未实现。
- 原生编辑器使用 egui 文本编辑和 syntect 高亮，与 Monaco 的语言服务、插件和所有编辑快捷键并不等价。文件限制为 2 MiB，不可无损转换为 GBK 的内容会拒绝保存。
- 上传、下载、复制不跟随符号链接；删除链接只删除链接本身。Windows 不允许的名称、大小写冲突、递归超过 64 层会报错。远程覆盖要求服务器支持原子替换。
- 文件任务使用独立 SSH 连接，服务器需要允许多个并发连接。网络请求超时为 30 秒；取消在当前网络请求结束或超时后生效。终端输入和渲染不等待文件任务。
- macOS 和 Linux 支持原生构建。Finder 原生文件拖出尚未移植，可以使用下载按钮。Linux 需要可用的 Secret Service 保存凭据。
- macOS 界面的中文汉字和全角标点优先使用系统苹方简体，通过 Core Text 绘制。缺少字形时保留 egui 的字体回退。终端和代码编辑器使用独立的等宽字体设置。
- 字体设置支持搜索本机字体、选择 TTF/OTF/TTC 文件和预览。不会把用户字体打包分发。显示缩放、不同输入法、Vim/tmux 的完整交互仍需要跨设备验收。
- 不据此宣称已经获得某个性能提升比例。实际 GPU 后端写入配置目录的 `rendering.json`；本机验证使用 RTX 4070 / Vulkan。

## 从源码构建

Windows 需要 Rust stable（最低版本见 Cargo.toml）、Visual Studio 的「使用 C++ 的桌面开发」工作负载。首次构建脚本会在项目缓存下载经过 SHA-256 校验的便携 Perl，以静态构建 OpenSSL；不做系统安装。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 build
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 run
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 test
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 lint
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 package
```

构建输出位于 `.codex-cache/rust-target`，便携包位于 `.codex-cache/releases`。使用相同脚本构建可避免 C++ 环境变化触发 OpenSSL 重编译。

macOS 可使用 `cargo build --locked -p jayxterm-native`，需要 Xcode Command Line Tools；Linux 需要 C/C++ 构建工具、Perl、pkg-config、X11/Wayland、DBus 的开发包。

## 验证

本机通过的检查和未验证范围见 [验证记录](VERIFICATION.md)。从仓库根目录运行以下命令。

构建调试版后，可以使用 Node.js 启动本地 SSH/SFTP 测试服务器。测试依赖只安装在 `scripts/` 下，构建和运行原生应用均无需 npm。

```sh
npm --prefix scripts ci --ignore-scripts
node scripts/rust-check.cjs
```

Windows 拖放和界面检查使用以下命令。

```powershell
node scripts/native-drag-check.cjs
node scripts/native-drag-pump-check.cjs
& ./.codex-cache/rust-target/debug/jayxterm-native.exe --profile .codex-cache/native-ui-qa --smoke-result .codex-cache/native-ui-qa/result.txt
# 对打包后的 EXE 检查欢迎页、设置、会话窗口、四分屏与跨窗口移动
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust-ui-check.ps1
```

SSH 验证只访问本地测试服务器，密钥和测试配置写入独立缓存；系统测试凭据在验证后删除。界面冒烟测试需要可交互桌面和支持 `printf` 的本地 Shell，生成四分屏 GPU 截图及结果文本。

第三方许可见 `THIRD_PARTY_NOTICES.txt`。许可证清单由 cargo-about 0.9.3 根据锁定的 Windows 依赖生成；模板和配置在本目录中。

```powershell
cargo about generate --locked --fail --target x86_64-pc-windows-msvc -c rust-native/about.toml -o rust-native/THIRD_PARTY_NOTICES.txt rust-native/licenses.hbs
```
