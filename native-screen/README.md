# Dusklink 桌面屏幕共享

`targets()` 枚举当前可用窗口和显示器，仅在本机显示标题。用户确认后，调用 `Capture::share(source, height, fps, tier)`。调整画质时传入原来的 `capture.source()`。窗口失效时不会自动切换到桌面。停止时释放 `Capture`。旧接口 `Capture::start` 和 `Capture::with_bitrate` 仍使用整个主显示器。

macOS 14 及以上通过 ScreenCaptureKit 的独立窗口或显示器过滤器采集，通过管道将 RGBA 图像交给 FFmpeg 的 libx264 编码。桌面端在 Mac 上以 1280 × 720、30 FPS 发起共享，不采集系统声音。只有发起共享需要系统录屏权限。

## Windows 传输模式

- FFmpeg 9.1 的 `gfxcapture` 根据 HWND 或 HMONITOR 采集，保留纵横比。关闭或最小化目标窗口会停止共享。NVIDIA NVENC 直接接收 D3D11 纹理，其他编码器在 GPU 缩放后读取画面。H.264 依次尝试 NVENC、Intel QSV、AMD AMF、CPU libx264。解码先尝试硬件加速，失败后使用 CPU。
- 若所有 H.264 编码器均不可用，停止共享并显示错误。观看者的安装状态只影响该观看者。
- H.264 每位观看者的目标码率如下，单位为 Mbps。`tier` 分别为 0、1、2。实际帧率和码率受画面变化、设备和网络影响。

| 分辨率 | FPS | 省流 | 标准 | 高清 |
| --- | ---: | ---: | ---: | ---: |
| 720p | 30 | 1.5 | 3 | 4.5 |
| 720p | 60 | 2.5 | 4.5 | 6.5 |
| 720p | 120 | 4 | 7 | 10 |
| 1080p | 30 | 2.5 | 4.5 | 7 |
| 1080p | 60 | 4 | 7 | 12 |
| 1080p | 120 | 6.5 | 12 | 18 |
| 4K | 30 | 8 | 14 | 20 |
| 4K | 60 | 12 | 20 | 30 |

每次 `Capture::poll()` 最多返回一个 2 MiB 以内的 H.264 Annex B 访问单元。通话层应保留包边界，按序传入 `Decoder::push`。H.264 每秒请求关键帧，接收方中途加入时需等待下一组解码参数。默认预览为 720p，可用 `Decoder::with_height` 指定 720、1080 或 2160。`Decoder::for_display` 直接输出 GPUI 使用的 BGRA 字节顺序。

## 按需安装 FFmpeg

在客户端的「设置与扩展 → 屏幕共享」下载对应平台的 FFmpeg 插件。发起和观看共享都需要通过校验的插件，包括经典房间。未安装时，观看者可以从共享画面进入下载页，安装后等待下一个关键帧。发起共享仍需要本人确认共享范围。

桌面端只向当前连接的 Dusklink 服务端请求安装包，沿用原有端口和 TLS 配置。服务端首次按需下载并缓存，离线部署可以提前准备文件，详见[服务端共享插件说明](../server/docs/backend.md#桌面端共享插件)。已安装的插件仍可直接使用。

Windows 客户端核对 FFmpeg 9.1 压缩包大小和 SHA-256 后，调用系统自带的 `tar.exe` 仅提取 `ffmpeg.exe`。再次校验程序后安装至 `%LOCALAPPDATA%\Dusklink\components\ffmpeg-9.1`。macOS 按 CPU 架构请求 FFmpeg 8.1.2 的 arm64 或 x64 可执行文件，校验大小和 SHA-256 后安装到 `~/Library/Application Support/Dusklink/components/`。客户端只使用通过校验的程序。

桌面客户端通过 `set_binary_resolver` 指定组件。只有独立使用该模块且未设置解析器时，才会检查 `DUSKLINK_FFMPEG`、程序目录和 PATH。`package-ffmpeg.ps1` 用于单独的编解码测试，客户端构建无需下载 FFmpeg。构建来源与许可见 [SOURCES.md](vendor/SOURCES.md)。

## 验证

在仓库根目录执行以下命令。第二条会把测试程序和测试用 FFmpeg 放入 `.build/ffmpeg-smoke`，清除进程内的覆盖路径并限制 PATH，再用 lavfi 合成画面测试硬件和 CPU 编解码。两组测试均不读取桌面。

```powershell
cargo test --manifest-path native-screen/Cargo.toml --locked
./native-screen/test-package.ps1
```
