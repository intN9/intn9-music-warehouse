# main 分支保护清单（用户已拍板：仅 Repository admin bypass）

> 本文件只列清单和说明，不代替管理员操作。T-005 无法用代码强制
> GitHub 分支保护；管理员照单开启 `protect-main` 后，“main 禁直推 + PR 必过检查”才生效。

## 决策（2027-01-01 用户拍板方案③）

用户原话选项：**「仅 admin bypass，接受挡热更新」**。

- `main` 开 `protect-main` ruleset：Active、target `main`、禁直推、PR + CI 必过。
- Bypass list **仅 `Repository admin`**。
- `github-actions[bot]` **无 bypass 例外**（个人仓也无法把 GitHub Actions 加入 bypass）。
- 已知影响：`.github/workflows/gzip-hotupdate.yml` 的 `github-actions[bot]` 直推 `main` **将被分支保护挡住**，热更新自动打包链路会失败，用户已明确接受。
- 后续事项：把热更新 bot 改为走 PR（与热更新签名一起做），本轮不做、不在 T-005 scope。

## 保护项清单（`protect-main` ruleset）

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
- Bypass list：**仅 `Repository admin`**（不要加 `GitHub Actions` / `github-actions[bot]`）

## 热更新直推的已知影响

现状：`.github/workflows/gzip-hotupdate.yml` 在 `main` 收到
`index.html` / `app-index.html` 推送后，由 `github-actions[bot]` 直接把
重新打包的 `*.gz` 提交推回 `main`。按 2027-01-01 决策，该 bot 直推没有
bypass 例外，开启 `protect-main` 后会被拒绝，热更新自动提交将中断。
后续把 bot 改为走 PR（与热更新签名一起做）后再恢复该链路；在此之前不要
为了恢复热更新而私自添加 bot bypass。

## 开启后建议验证

1. 直接向 `main` 推送普通改动 → 被拒绝。
2. 开一个只改文档的 PR → `lint`、`build` 仍应被触发并变绿。
3. 故意让测试/前端检查失败的 PR → 至少一个必过检查变红，Merge 按钮被禁用。
