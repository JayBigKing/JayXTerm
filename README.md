<img src="assets/jayxterm.png" alt="JayXTerm" width="72" height="72">

# JayXTerm Rust 原生版

JayXTerm 是一款 SSH / SFTP 桌面工作台，支持本地终端、多窗口、四分屏、文件传输和远程编辑。界面使用 egui 和 wgpu，终端基于 Alacritty 内核。

`feat/rust-native` 分支只维护 Rust 原生应用。原 Electron 版保留在 [MagnificoChen 分支](https://github.com/JayBigKing/JayXTerm/tree/MagnificoChen)。

## 开始使用

Windows 用户可以从 [原生版构建记录](https://github.com/JayBigKing/JayXTerm/actions/workflows/rust-native.yml) 下载成功构建的 `JayXTerm-Rust-Windows-x64` 产物。解压其中的便携包，保留同目录下的拖放助手和 DLL，双击 `JayXTerm.exe`。

点击左侧搜索框旁的 **＋** 新建会话。首次连接成功后，左侧会显示当前服务器的文件树。点击竖向的「连接」标签可继续打开其他服务器。

已有会话可通过「工作台 → 导入会话」从旧版 `sessions.json` 迁移。原生版使用独立配置目录，旧版加密密码和私钥口令需要重新输入。

## 从源码运行

在仓库根目录执行命令。构建和运行应用只需原生工具链，具体环境要求见[构建说明](rust-native/README.md#从源码构建)。

**Windows PowerShell**

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/rust.ps1 run
```

**macOS / Linux**

```sh
cargo run --locked -p jayxterm-native
```

## 验证

运行 `cargo test --locked -p jayxterm-native` 可执行单元测试。Windows 可使用 `scripts/rust.ps1 test` 初始化构建环境并测试。只有本地 SSH/SFTP 集成测试和 Windows 拖放检查会用到 Node.js，测试依赖单独放在 `scripts/` 下。

[使用指南](rust-native/README.md) · [验证记录](rust-native/VERIFICATION.md) · [许可证](LICENSE)
