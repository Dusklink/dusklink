# 参与 Dusklink 开发

欢迎在 [Issues](https://github.com/Dusklink/dusklink/issues) 中报告问题或建议功能。遇到问题时，请写明版本、操作系统、客户端类型、复现步骤、预期和实际结果。分享截图或日志前，请遮盖密码、令牌、邀请码和私人消息。

## 本地运行

### 服务端与网页版

安装稳定版 Rust，在仓库根目录运行以下命令。网页已嵌入服务端，运行时无需 Node.js。

```sh
cargo run --locked -p dusklink-server -- 127.0.0.1:47830 --web 127.0.0.1:8787 --db ./dev.sqlite3
```

打开 [本机网页版](http://127.0.0.1:8787/)。使用独立的开发数据库，避免对真实社区数据运行测试。

### Windows 客户端

需要 Windows x64、Rust stable MSVC 工具链、Visual Studio C++ 构建工具和 Windows SDK。保留服务端窗口，在另一个 PowerShell 终端运行以下命令。

```powershell
cargo run --locked -p dusklink
```

客户端连接 `127.0.0.1:47830`。界面代码位于 `src/ui`，通话逻辑在 `src/call.rs`。组件文档见[音频处理](native-audio/README.md)、[屏幕共享](native-screen/README.md)、[WebRTC](native-rtc/README.md) 和[扩展](extensions/README.md)。

### macOS 客户端

在 macOS 14 或更新系统安装 Xcode（含 Swift 工具链和 macOS 26 或更新的 SDK）、稳定版 Rust 和 Python 3。用 `cargo run --locked -p dusklink` 调试，用以下命令打包。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash build-macos.sh arm64
bash build-macos.sh x64
```

不传架构时默认构建本机版本。产物在 `dist-macos/`，文件名与更新器匹配。脚本会只读挂载生成的 DMG，核对应用架构、版本、隐私权限说明、签名和 Applications 快捷方式。脚本默认使用本地临时签名。可通过 `MACOS_SIGN_IDENTITY` 指定签名身份。公开分发前还需完成 Developer ID 签名及 Apple 公证。CI 的 macos 任务分别上传两种架构的 DMG 和校验文件。

## 测试

仅修改服务端时，可在 Linux 或 Windows 运行 `cargo test --locked -p dusklink-server`。完整工作区在 Windows 和 macOS 上检查。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

音频、屏幕共享和 WebRTC 模块各自维护锁文件。修改这些模块时，单独运行对应的测试。

```powershell
cargo test --locked --manifest-path native-audio/Cargo.toml
cargo test --locked --manifest-path native-screen/Cargo.toml
cargo test --locked --manifest-path native-rtc/Cargo.toml
```

浏览器通话和容器重启测试见 [CI 工作流](https://github.com/Dusklink/dusklink/blob/main/.github/workflows/ci.yml)。音频自动化测试使用合成信号。涉及设备切换、蓝牙或回声消除时，请在提交说明中写明实测设备和仍需验证的场景。

分支推送、Pull Request 和手动运行 CI 时会执行完整测试。发布前请确认目标提交已通过测试。推送 `v` 开头的发布标签时跳过测试，只构建、校验并上传 Windows、macOS 和 Linux 发布包。

CI 按任务和架构缓存 Rust 依赖。Windows 和 macOS 在打包输入、编译器和运行器镜像版本一致时复用成品，上传前仍会核对 SHA-256。修改打包输入范围时，请同步检查 [缓存键脚本](.github/scripts/desktop-key.sh) 中的排除项。

## Windows 打包

在仓库根目录运行 PowerShell。生成安装包需要安装 NSIS 3，并将 `makensis.exe` 加入 PATH。

| 命令 | 输出 |
| --- | --- |
| `.\build.ps1 -Release` | 通用客户端、服务端和便携 ZIP，默认输出到 `dist` |
| `.\build.ps1 -Release -Installer` | 在上述文件之外生成 Windows 安装包 |
| `.\build.ps1 -Release -WebOnly -OutputDirectory dist-web` | 服务端和内置网页 |
| `.\release-windows.ps1` | 通用与公益服安装包、两个 ZIP 和校验文件，默认输出到新目录 `dist-release` |

发布脚本用 `-InstallerOnly` 生成公益服安装包 `Dusklink-Setup-x64-Public-Server.exe`，仅连接 `tls://dusklink.lnatpunblhna.org:47830`，再用 `-Installer -IncludeWebZip` 生成通用安装包和两个 ZIP。两个 ZIP 包含同一个 `dusklink-server.exe`，单独构建网页版时仍可用 `-WebOnly`。

`build.ps1 -ServerAddress "tls://chat.example.com:47830"` 预填可编辑的服务器地址，本机已保存的地址优先。要构建固定地址版，请参考 `release-windows.ps1` 中的 `DUSKLINK_FIXED_SETUP` 和 `-ServerAddress`。构建客户端无需下载 FFmpeg。

## 发布桌面更新

请保持客户端和服务端的 Cargo 版本一致，使用 `v主版本.次版本.修订号` 标签。将同一正式版的 Windows 安装包和 macOS DMG 放到独立目录，保留[预定义文件名](server/src/protocol.rs)。确认文件来源和校验值后，在保管发布私钥的机器上运行以下命令。

```powershell
cargo run --locked -p dusklink-server --example publish_updates -- sign "$HOME/.dusklink-release/updates.key" dist-release
```

工具使用服务端包版本号，仅对目录中存在的受支持安装包生成签名清单 `dusklink-updates.json`。把它与安装包、完整的 `SHA256SUMS.txt` 一同上传到正式版，或将清单和对应安装包按[本地分发说明](server/docs/backend.md#桌面客户端更新)放到服务器。客户端只接受比当前版本新的正式版。

请离线备份私钥，勿将其提交、上传至发布页或复制到分发服务器。公钥 `server/src/update.pub` 随客户端和服务端一起编译。独立发行版应在首次构建前清空该公钥文件，再用同一工具的 `init 私钥路径` 命令生成自己的密钥对。更换公钥后旧客户端无法验证新签名。

官网源码在 `website/`。使用 Python 3.11 或更高版本运行 `python website/build.py dist-release dist-site`，用 `python -m http.server 8000 --bind 127.0.0.1 --directory dist-site` 预览。正式发布后，`website.yml` 从最新正式版获取固定安装包与校验文件，核验后一起部署到 Pages。也可在 Actions 手动重新部署。发布前请确认安装包文件名与签名清单、官网构建脚本及工作流一致。

## 提交更改

从 `main` 创建分支，尽量让每个 Pull Request 聚焦一个问题。说明改动原因、验证方式和结果。界面调整可附截图，涉及用户操作或配置变化时请同步更新相关文档。
