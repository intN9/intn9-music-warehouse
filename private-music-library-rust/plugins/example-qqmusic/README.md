# QQ 音乐插件（示例骨架）

这是给第三方数据源作者的最小骨架，**未实现真实 QQ 音乐接口**，
调用会明确返回「示例骨架：未实现」，不会冒充可用。

照 `../../PLUGIN.md` 把 `stub.py` 里每个 method 的 TODO 换成真实接口，
Windows 分发时打包成 exe 并改 `plugin.json` 的 `command`，
整个文件夹放进本体 exe 同目录的 `plugins/` 即可被发现。
