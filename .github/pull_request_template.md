## 任务卡

- Task: `T-xxx`（PR 标题带任务号，例如 `[T-005] 仓库规范落地`）
- 分支: `task/T-xxx-...`

## 改动范围

<!-- 只写本卡 scope 内的文件/模块；卡外问题另开任务卡，不混进本 PR。 -->

-

## 验收检查（白名单）

勾选本 PR 适用的检查；检查名只认白名单：
`unit-tests` / `lint` / `typecheck` / `build` / `manual-smoke` / `test-report` / `doc-review`。
白名单外先与 muse 确认，不要自行改名。

- [ ] `build`
- [ ] `lint`
- [ ] `unit-tests`
- [ ] `typecheck`
- [ ] `manual-smoke`
- [ ] `test-report`
- [ ] `doc-review`

## 本地验证

<!-- 贴命令 + 关键结果行；不要贴 token / 密钥 / 完整大日志。 -->

```text

```

## 风险与回滚

- 风险：
- 回滚：

## CI / 分支保护说明

- PR 必过检查（后续分支保护所需 check 名）：`lint`、`build`、`hotupdate-gate`
  （见 `.github/workflows/build-windows.yml`，由 `pull_request` 事件触发）。
- `lint`：前端内联脚本语法 + `index.html.gz` 同步检查，加 Rust `clippy`。
  Clippy 目前只报告警告、不以 `-D warnings` 卡存量警告；编译错误/deny 级 lint 会失败。
- `build`：Rust 单元测试 + `cargo tauri build --no-bundle` + 产物冒烟。
- `hotupdate-gate`：同一候选 SHA 上的 lint/build 都成功后，验证清单 SHA256、
  版本单调和所有产物，再独立重打包复验；不会自动写 main 或发布。
- 热更新 PR 最新 head/base 和测试 merge SHA：
- CI 三项运行链接（均须 success，不接受 skipped/cancelled）：
- 热更新 PR 合并即发布；必须等 Muse 核证、老板批准，并核对 main 未变化。
- 分支保护（main 禁直推）当前暂缓；需老板批准并在 GitHub 设置开启，
  清单见 `.github/BRANCH_PROTECTION.md`。
