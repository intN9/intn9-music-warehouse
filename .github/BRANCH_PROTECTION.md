# main 分支保护与热更新门禁

> 用户 2027-01-01 原决策④：暂缓开启分支保护。军令 02 删除旧的
> gzip-hotupdate bot 直推发布链路，但**本轮不修改 GitHub 仓库设置**。

## 当前状态和边界

- 本仓 owner 为个人账号，先前规则集的 GitHub Actions bypass 无法启用；
  旧 workflow 因而在未受保护的 main 上提交压缩包，并造成跨提交发布窗口。
- 军令 02 移除该 workflow。所有候选产物必须随任务分支进入同一 PR，
  lint/build/hotupdate-gate 都通过后才有资格提交 Muse 核证与老板验收。
- 未经授权不直接 push main，不合并、不打 tag、不发完整包或 Release。
  由于已决定暂缓开启分支保护，仓库代码和 CI **不能技术性禁止**
  拥有 main 写权限的管理员绕过 PR，或合并失败/过期的检查。
  push main 触发 CI 只是事后告警，不是防止直接发布的门禁。
- CI 不配置 contents:write、不保留 checkout 凭据、没有推送/自动合并/发布步骤。
  旧的 gzip-hotupdate 自动写入 main 不再需要 GitHub Actions bypass。

## 后续建议（仅方案，需老板批准后改设置）

启用 protect-main ruleset，且无需 bot bypass：

- Target: default branch main；Restrict deletions 和 Block force pushes 开启；
- Require a pull request before merging；
- Require status checks to pass 且 Require branches to be up to date；
  必需检查为 lint、build、hotupdate-gate（全部来自 build-windows.yml）。
- 不设绕过 CI/PR 的 bypass；保留实际需要的独立人工审批条件。
- 历史分支规则曾因个人仓无法加入 Actions actor 而无法兼容 bot 直推，
  现已由本 PR 消除该冲突。具体 GitHub 设置/权限需要用户批准后核对并启用。

## 验收纪律（当前手动执行）

1. 确认 PR 最新 head、测试候选 merge SHA（github.sha）以及 base SHA 都正确，
   若 main 或 PR 有新提交，应更新候选并重新跑全部检查；禁止拿旧绿灯合并。
2. 三个检查明确全部 success，不接受 skipped/cancelled；hotupdate-gate
   对 lint/build 非 success 的结果直接失败。
3. 审批完成才允许合并含完整候选产物的 PR。一次原子 Git ref 更新替代
   先推 manifest、后等 bot 上传 gz/zip 的发布过程。
4. 详见 [热更新发布与完整包客户端方案](../HOTUPDATE_RELEASE.md)。
