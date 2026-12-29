# release-source · 私人音乐库公开源码

build 63 热更新（`2026-12-29-61648.63`，2026-12-29）公开源码入口。

## 文件

- [`../app-index.html`](../app-index.html) — 音乐库 app 本体，热更新文件，入口保留
- [`../index.html`](../index.html) — Carbon 宣传页（首页）
- [`../version.json`](../version.json) — 热更新版本
- [`index.html`](index.html) — 本目录的 Pages 入口

线上：https://intn9.github.io/intn9-music-warehouse/ · app：https://intn9.github.io/intn9-music-warehouse/app-index.html

## 热更新脱敏清单

- [x] 无个人本机路径（已查 `/Users/`）
- [x] 无密钥串（已查 `ghp_` / `github_pat_` / `sk-`）
- [x] 第三方 token 由使用者在本机填写、仅本机保存，不随源码发布
- [x] 私有构建包、签名与证书材料不进入公开仓库
- [x] 宣传页与 app 分离：首页为 Carbon 宣传页，app 保留在 `app-index.html`
