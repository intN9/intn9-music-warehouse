# AI 标注接入口

新架构版（Tauri 2 + SQLite）内置 AI 标注接口，各种 AI 都能给用户自己的库标注。

## 方式一：软件内填接口（推荐）
设置 → AI 标注：选服务商（DeepSeek / 通义千问 / Kimi / 智谱 GLM / OpenAI /
Ollama 本地 / 自定义），填自己的 API Key，点「测试」确认通，再点「开始标注」。
- 任何 OpenAI 兼容接口（`/chat/completions`）都能接，自定义填地址+模型名即可。
- Key 只存本机 `data/ai-config.json`，只发往用户填的地址，不回传、不上传。
- 一次 300 首、分 6 次发（每次 50 首），只标你的收藏里缺标注的歌，不覆盖已有标注。
- 算法与标注指令一致：按专辑查一次发行时间/发行公司/简短介绍和曲风依据，
  同专辑共用；逐首定情绪/能量/曲风微调，不整张专辑套同一个值。
  唯一可信数据源：Discogs、Rate Your Music、Pitchfork、MusicBrainz、Bandcamp、
  Beatport、AllMusic、Wikipedia、艺人官网/厂牌页，互相对比一致才采信；
  能联网先查再标，查不到留空不编造，空标签在全部可标注的标完后再次搜索重试。
  简短介绍只写可查证事实（如第几张录音室专辑），不要背景故事。
- 结果存本机 `data/ai-ann.json`，来源标 AI；介绍/发行时间/发行公司显示在
  播放界面的标注信息里，往下滚动看。

## 方式二：外部 AI 工具导入
Claude Code / Codex / 自己的脚本等任何 AI，标注后 POST 到本地服务导入：
`POST http://127.0.0.1:8734/api/ai/import`（需已登录的 session cookie）
```json
{"ann":{"<歌曲id>":{"m":["梦幻"],"g":["shoegaze"],"e":6,"rd":"1991","lb":"Creation","intro":"某某的第二张录音室专辑收录曲","model":"你的AI名"}}}
```

## 说明
- BPM/调性仍由软件本地自动分析 + Deezer 精确匹配补，不靠 AI 猜。
- 情绪/曲风/能量/发行信息这类语义标注才走 AI；不用 AI 时情绪/曲风/发行信息不会自动生成，BPM/调性/能量照样自动补。
- 软件更新不强制：热更新只手动检查，发现新版可选更新，不自动下载。
