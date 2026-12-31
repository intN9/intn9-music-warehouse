# main 分支保护方案（2027-01-01 用户拍板④：暂缓开启）

> 本文件只记录决策、原因与后续选项，不代替管理员操作。T-005 无法用代码强制
> GitHub 分支保护；当前按用户 2027-01-01 决定暂缓开启，CI 与 PR 模板先落地，
> 纪律上走任务分支 + PR + `lint`/`build` 必过。

## 当前决定（2027-01-01 用户拍板④：暂缓分支保护）

- 用户 2027-01-01 更正选择 **④ 暂缓分支保护**：不开启 `protect-main` ruleset，
  不改任何分支保护设置，不挡热更新；此前的方案①（bot bypass）与方案③（仅 admin bypass）
  均作废。
- 原因：本仓 owner 为个人账号 `intN9`（非组织），个人仓无法把
  `GitHub Actions` / `github-actions[bot]` 加入 bypass：
  - 规则集 API 创建带 `GitHub Actions` bypass 返回 422：
    `Actor GitHub Actions integration must be part of the ruleset source or owner organization`；
  - classic 分支保护的 bypass 列表只允许在仓库属于组织时添加 actors。
  - 因此方案 1（保留热更新 bot 直推例外）在个人仓不可行；直接开启无 bot bypass 的保护
    会挡住 `gzip-hotupdate` 的 `github-actions[bot]` 直推 `main`，中断热更新。
- 现状（暂缓期间）：保留 `.github/workflows/gzip-hotupdate.yml` 的 bot 直推链路照常工作，
  不开启 `protect-main` / ruleset；CI 与 PR 模板先落地，PR 必过检查 `lint`、`build`
  照常运行，合并走分支 + PR 纪律。

## 后续选项（等用户/Muse 在以下两项间再选，本轮不做）

1. **把仓库迁移/转入 GitHub 组织**：之后可在 `protect-main` ruleset 增加
   `GitHub Actions` bypass + `Repository admin`，既开保护又保留热更新 bot 直推（公开仓 Organizations 免费）。
2. **把 `gzip-hotupdate` bot 改走 PR**（与热更新签名一起做），再启用无 bot bypass 的保护
   （bypass 仅 `Repository admin`）。

## 未来开启时的参考配置（当前未启用）

- 名称：`protect-main`；状态：`Active`
- Target：Include default branch（`main`）
- Restrict deletions：开；Block force pushes：开
- Require a pull request before merging：开（Required approvals = 0）
- Require status checks to pass：开，必过检查名 `lint`、`build`
  （由 `.github/workflows/build-windows.yml` 的 `pull_request` 事件产生；
  两个 job 的 `name` 即 check 名。不要给 PR 加 paths 过滤，否则检查不触发。）
- Bypass list：按届时选定的后续选项配置（转组织后加 `GitHub Actions`；bot 改走 PR 后仅 `Repository admin`）

## 验收与纪律

- 按用户当前决定，不创建 ruleset、不改分支保护设置；不动 `gzip-hotupdate.yml`。
- 开 PR 时 `lint`、`build` 仍自动运行；故意失败的 PR 应至少有一个必过检查变红。
- 待用户/Muse 选定后续选项（转组织 或 bot 改走 PR + 签名）后，另开任务卡实施分支保护。
