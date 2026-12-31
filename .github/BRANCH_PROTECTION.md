# main 分支保护清单（用户已拍板方案 1，需仓库管理员开启）

> 本文件只列清单和说明，不代替管理员操作。T-005 无法用代码强制
> GitHub 分支保护；管理员照单开启后，“main 禁直推 + PR 必过检查”才生效。

## 保护项清单（仓库 admin 侧开启；DSH 不碰仓库设置）

用户决定：**main 开分支保护（禁直推、PR + CI 必过），热更新 bot 账号开
bypass 例外照常直推；bot 改走 PR 排后续与热更新签名一起做。**

建议在 GitHub 仓库 Settings → Rules → Rulesets → New branch ruleset 配置：

- 名称：`protect-main`；状态：`Active`
- Target：Include default branch（`main`）
- Restrict deletions：开
- Block force pushes：开
- Require a pull request before merging：开（Required approvals = 0）
- Require status checks to pass：开
  - 必过检查名：`lint`、`build`
    （由 `.github/workflows/build-windows.yml` 的 `pull_request` 事件产生；
    两个 job 的 `name` 即 check 名。不要给 PR 加 paths 过滤，否则检查不触发。）
  - 建议同时开 Require branches to be up to date before merging
- Bypass list：`GitHub Actions`（热更新 bot 例外）和 `Repository admin`
  （若界面找不到 `GitHub Actions` 选项，先停下截图回报，不要乱选）

## bot 热更新直推例外说明

现状：`.github/workflows/gzip-hotupdate.yml` 在 `main` 收到
`index.html` / `app-index.html` 推送后，由 `github-actions[bot]` 直接把
重新打包的 `*.gz` 提交推回 `main`。方案 1 保留 bot 的 bypass 例外，
因此该直推照常工作；后续把 bot 改为走 PR（与热更新签名一起做），
届时可移除该例外。风险：bot 绕过必需检查，需定期审计。

## 开启后建议验证

1. 直接向 `main` 推送普通改动 → 被拒绝。
2. 开一个只改文档的 PR → `lint`、`build` 仍应被触发并变绿。
3. 故意让测试/前端检查失败的 PR → 至少一个必过检查变红，Merge 按钮被禁用。
