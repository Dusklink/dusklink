# Dusklink 下载站

官网是静态站点。页面中的语音房使用本地示例数据，不连接聊天服务，也不会申请麦克风或屏幕权限。

「登录」「注册」和「在浏览器中打开」会让用户输入社区网址或邀请链接。官网只负责跳转，不收集账号和密码。注册入口会添加 `?register=1`，保留邀请链接的 `#join=…`。未支持此参数的旧版服务器仍需手动切换到注册页。

## 直接部署

将发布包解压到静态站点目录，确保入口为 `index.html`，并保留 `images/` 和 `downloads/` 的相对路径。站点可以放在域名根目录或子目录下。请将站点与服务端内置的网页版分开托管。

构建脚本会从 `assets/` 复制品牌标志，从 `server/src/web/` 复制山景、Inter 可变字体及其[许可证](../server/src/web/LICENSE-Inter.txt)。部署时请保留这些文件。网页字体由本站提供。

Windows Public Server（公益服）安装包随站点分发。其他客户端从对应版本的 GitHub Release 下载。若校验清单里没有某个可选客户端，链接会打开该版本的发布页。

## 重新构建

在仓库根目录使用 Python 3.11 或更高版本运行。下面的命令还需要已登录的 GitHub CLI。

```sh
tag=$(gh release view --json tagName --jq .tagName)
packages="dist-packages/$tag"
gh release download "$tag" --dir "$packages" \
  -p 'Dusklink-Setup-x64-Public-Server.exe' -p '4dm-Setup-x64-TLS-*.exe' -p SHA256SUMS.txt
python3 website/build.py "$packages" dist-site --tag "$tag"
python3 -m http.server 8000 --bind 127.0.0.1 --directory dist-site
```

打开 [本地预览](http://127.0.0.1:8000/)。构建脚本会比对安装包和同一版本的 SHA-256 清单，并将版本、大小、校验值和下载链接填入模板。省略 `--tag` 时使用根目录 `Cargo.toml` 的版本。v1.0.6 仍使用重命名前的发布文件名。

打包时使用干净的输出目录，在仓库根目录运行以下命令。生成的压缩包内直接包含入口文件。

```sh
python3 -c "import shutil; shutil.make_archive('dist-dusklink-site', 'zip', 'dist-site')"
```

## 验证

在仓库根目录运行构建测试。浏览器测试需要上面的预览服务保持运行，并安装 Node.js 和 Chrome。可通过 `CHROMIUM` 指定其他 Chromium 可执行文件。

```sh
python3 -m unittest website.test_build
npm install --prefix .build/website --no-save playwright-core
NODE_PATH="$PWD/.build/website/node_modules" SNAPSHOTS=".build/website/screens" \
  node website/test_browser.cjs http://127.0.0.1:8000/
```

测试会检查 1440、1280、768、390 和 320 像素宽度的排版、减少动态效果、频道与通话操作、校验信息和社区跳转，并将截图存入 `SNAPSHOTS` 指定的目录。
