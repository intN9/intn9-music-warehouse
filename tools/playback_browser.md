# 播放队列 / 下一首预载 / 无缝回归

本目录有两个独立的测试入口：

- `node --test tools/playback_regression.test.cjs`：无需第三方依赖，抽取真实热更 HTML 的播放引擎和队列 DOM 事件处理函数，使用确定性的模拟媒体元素和时钟，**不启动播放器、没有网络、默认无声**。用于 CI 快速门禁。
- `python tools/playback_browser.py`：用真实 Chromium 加载完整热更 HTML，通过 loopback HTTP server 提供自己生成的、纯静音 PCM WAV 与 Range 响应。默认 headless、`--mute-audio`，并为两媒体元素设置 `muted=true`；不读取个人库、不登录、不使用网络音源；浏览器页面其他外部请求一律拦截。可选输出原版与候选版自然结束到开始播放事件间的间隙。

## 复测

有 Python + Playwright 时，默认使用 Playwright 安装的 headless Chromium（安装工具只需一次）：

```sh
python -m pip install playwright
python -m playwright install --only-shell chromium
git show 0ba5f74ec1aea43906e9b2ff9962d96443379385:app-index.html > /tmp/pml-baseline.html
node --test tools/playback_regression.test.cjs
python tools/playback_browser.py --baseline /tmp/pml-baseline.html --runs 3
```

也可指定已安装的 Chromium/Edge（`--executable /path/to/browser`），脚本仍会启用 headless、`--mute-audio` 和 `--autoplay-policy=no-user-gesture-required`。本机实际 Chromium 缺失、Playwright 默认下载返回 HTTP 403，故本次在 Linux 云端独立临时目录从 npm 公共包 `@sparticuz/chromium@158.0.1` 中解压 headless Chromium 158.0.8127.0（没有执行包安装脚本、没有更改用户设备），命令如下：

```sh
mkdir -p /tmp/pml-browser-02
cd /tmp/pml-browser-02
npm --cache /tmp/pml-browser-npm-cache pack @sparticuz/chromium@158.0.1 --ignore-scripts --silent
tar -xzf sparticuz-chromium-158.0.1.tgz package/bin/chromium.br
node -e "const fs=require('fs'),z=require('zlib');fs.createReadStream('package/bin/chromium.br').pipe(z.createBrotliDecompress()).pipe(fs.createWriteStream('chromium',{mode:0o755}));"
./chromium --version
# 返回仓库目录
python tools/playback_browser.py --executable /tmp/pml-browser-02/chromium --baseline /tmp/pml-baseline.html --runs 3
```

## 本次实际结果

版本源码基线：`0ba5f74ec1aea43906e9b2ff9962d96443379385`（.162 最终热更）。候选逻辑提交：`89d1d58d0a3f715af07d75cd9f22b19f55fc1232`。

确定性测试：原版 **1/9**（8 个失败），候选 **9/9**（0 失败）。覆盖删除下一首、撤销、自然结束、0.01s seek 阈值、曲目/平台/会话/实际 URL 不匹配、快速手动切歌后旧定时器失效、删除最后预载曲目及撤销、无关队列改动不丢预载、退出登录清除两媒体及旧定时器。

真实 Chromium：每轮播放 4 首 1.5s 静音 WAV，三次自然切歌；基线、候选交替各 3 轮。每次均严格断言 `playing` 事件的 UI 曲目 ID 及实际媒体 URL ID 与预期一致并自然结束。时间基准为 `performance.now()`，间隙 = 前一首 `ended` → 新一首 `playing`。

| 组别 | 第 1 次 (ms) | 第 2 次 (ms) | 第 3 次 (ms) | 9 样本中位数 | 最小–最大 |
| --- | --- | --- | --- | ---: | ---: |
| .162 原版 | 36.8 / 40.4 / 46.2 | 64.1 / 91.0 / 45.4 | 39.9 / 75.8 / 15.8 | 45.4 ms | 15.8–91.0 ms |
| 候选修复 | 51.1 / 34.8 / 41.2 | 11.9 / 52.4 / 26.7 | 11.1 / 26.9 / 21.6 | 26.9 ms | 11.1–52.4 ms |

本次中位数下降 40.7%；自然结束期间 `seeking` 事件 9→0；`waiting` 事件（含第一首起播）12→3。由于本轮有抖动，不能承诺每次间隙都更短。另在候选完整 HTML 中点击真实队列抽屉删除按钮、撤销按钮，并等待自然切换：
- 删除 B：预期 C，媒体 URL C，PASS。
- 删除 B 后撤销：预期 B，媒体 URL B，PASS。

脚本退出码 0，无页面未捕获 JavaScript 异常。以上为 Linux headless Chromium 媒体事件级时间，不是 Windows WebView2 + WASAPI 硬件实际扬声器输出延迟。真实流媒体/账号、大库、Windows 设备和网络延迟未覆盖；最终仍需在用户机器验收。
