# 标注库说明（公开源码为空库占位）

公开源码**不包含任何人的标注数据**。仓库里的
`private-music-library-rust/assets/annotations.db.gz` 是空库占位：
只有表结构（`annotations` / `album_tracks` / `albums` / `meta`）、零行数据，
由 `tools/make_empty_annotations.py` 生成，可随时复现核对。

## 空库构建会怎样

- CI 与本地按公开源码构建出的程序，首次运行把空库解到数据目录，
  登录、播放、下载、搜索等功能不受影响。
- 标注从零开始在本机补齐：软件自动分析补 BPM / 调性 / 能量；
  情绪 / 曲风 / 封面描述可接任意 OpenAI 兼容 AI 接口生成，
  或由外部工具经 `POST /api/ai/import` 导入（见
  `private-music-library-tauri/AI.md`）。刚登录时标注不多甚至没有都正常，
  随使用逐步补齐。
- 自动补的标注只存用户自己设备，不上传、不汇总。

## 自己已有标注库怎么办

把自己的 `annotations.db`（同表结构）放进程序数据目录即可：
程序只在该文件不存在时才写入空库占位，**已有库绝不覆盖**。
表结构见 `tools/make_empty_annotations.py`。

## 维护者注意

正式发布包必须与公开源码的 CI 构建一致才能走代码签名流程
（见 CODE_SIGNING_POLICY.md）。不要把私有标注数据塞回
`assets/annotations.db.gz` 再发布——CI 里有体积守卫会直接失败。
标注数据的分发如需另行提供，应作为独立数据包、与程序二进制分开。

## 前端 EMBEDDED 字段

前端文件里有一段 `const EMBEDDED={...}`，公开版恒为
`{"meta":{全 0},"physical":[],"handoff":""}`：不含任何人的专辑、
曲目、标注或实体收藏清单。登录后 meta 被你自己的收藏统计覆写，
实体收藏走 Discogs 同步（token 只存本机），标注走本机 SQLite
`/api/ann` 按需查询。热更新包（app-index.html）同样使用空 EMBEDDED，
build64 起已与公开源码一致。
