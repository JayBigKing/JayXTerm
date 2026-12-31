# Rust 原生版验证记录

## 2026-12-30 移除 Electron 后的 macOS 验证

在 Apple Silicon 上使用 Rust 1.101.0 构建调试版，格式检查、Clippy 和 14 项单元测试通过。

- 在没有根目录 `node_modules` 的临时目录中，仅安装 `scripts/` 的测试依赖，使用调试版完成本地 SSH、PTY、SFTP、远程编辑冲突及系统凭据库联测。
- Metal 界面检查通过，覆盖欢迎页、设置、会话窗口、四分屏终端及跨窗口移动。
- Windows 拖放助手已交叉编译为 x64 可执行文件。Windows 运行结果以对应的原生 CI 记录为准。

## Windows 初版验证

日期：2026-12-09。分支：`feat/rust-native`。本机：Windows x64、Rust 1.97.1、Visual Studio MSVC 14.51、NVIDIA RTX 4070。

### 已通过

- `cargo fmt --all --check` 与 `scripts/rust.ps1 lint`：格式检查、Clippy 全目标检查，无警告。
- `scripts/rust.ps1 test`：12 项单元测试，覆盖 UTF-8/GBK 分块解析、宽字符和全屏缓冲区、应用光标键、OSC 目录、软折行搜索、预测回显、路径保护、无损编码保存、加密私钥、导入和配置锁。
- 对发布版 `JayXTerm.exe` 执行 `scripts/rust-check.cjs`：实际连接本地 SSH/SFTP 服务，验证密码认证、错误密码和变化指纹拒绝、Ed25519、加密 Ed25519、RSA-4096、中文 PTY 输入输出及 132×43 resize、700 KB 递归传输、空目录、编辑保存冲突、跨会话复制、递归删除与根目录保护、操作系统凭据库往返。
- Rust 拖放服务到原 C++ OLE 助手的管道联测：按需清单、实际 SFTP 下载和 IStream 字节读取；另通过原组件的数据格式测试、SFTP 等待期间的 Windows 消息响应测试。
- 停滞下载的请求超时和取消：现有本地文件保持不变，`.part` 文件清理；同时 SSH 终端仍能在 3 秒测试期限内返回输入。
- 发布版原生 GUI：欢迎页、分类设置、会话对话框、四个本地 PTY 同时产生中文输出、标签移动到第二个原生窗口再移回，保留原连接及终端内容。截图由实际 GPU 渲染结果生成并检查。
- GPU 诊断：`renderer=wgpu`、`backend=Vulkan`、`adapter=NVIDIA GeForce RTX 4070`。这证明本机的原生 GPU 渲染路径，不构成性能提升比例的结论。
- 便携包包含 EXE、OLE 助手、MSVC 运行库、使用说明和第三方许可证；PE 导入检查没有 Node、Electron 或动态 OpenSSL 依赖。

本机详细报告保存在仓库缓存：`.codex-cache/native-qa/*/verification.json`；截图及 GPU 诊断保存在 `.codex-cache/native-release-ui-*/*/`。这些文件包含本机路径或终端环境信息，不纳入版本控制。

### 验证边界

- 真实资源管理器鼠标拖放手势、不同 Windows 显示缩放和输入法、Vim/tmux 全部交互尚未逐项完成人工验收。原生拖放管道联测不会冒充真实鼠标操作。
- SSH Agent 已接入 libssh2；本次自动化认证测试覆盖密码及私钥，没有运行用户的真实 Agent。
- macOS 和 Linux 没有在本机运行，新增 macOS CI 构建检查；Finder 原生拖出尚未迁移。
- 原生编辑器、会话导入和旧版密码迁移的差异见 [README](README.md#兼容边界)。旧密码仍需重新输入，不能称作与 Electron 版逐项完全等价。
- 新增 GitHub Actions 工作流后，远程 CI 的结果需以对应运行记录为准。

## 重现

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 test
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 lint
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 package
npm --prefix scripts ci --ignore-scripts
node scripts/rust-check.cjs .codex-cache/releases/JayXTerm-Rust-0.1.0-windows-x64/JayXTerm.exe
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust-ui-check.ps1
```
