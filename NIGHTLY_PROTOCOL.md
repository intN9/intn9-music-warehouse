# Muse × Dot 夜间接力协议

## 分工（当前）
- Dot：技术负责人、研发/测试执行主力，独立判断并修复可复现问题。
- Muse：顾问，仅提供产品/审美规则、问题线索与独立复核意见；不拥有发布审批或阻止普通开发的权力。
- 老板：方向、审美、正式发布及最终验收。Muse 的建议不是任意行动授权。

## 安全边界
- 正式更新从 main 提供；nightly 是研发候选集成分支，不是发布渠道。夜间不得直接写 main、合并 main、签名、打 tag、创建 Release 或热更/完整包发布。数据库或真实音乐库/系统权限改变需老板另批；默认不动视觉，测试默认静音、隐藏窗口。
- 共用 GitHub 账号 intN9。约定筛选条件同时满足：仓库 intN9/intn9-music-warehouse，作者 intN9，label `muse-order`，PR 标题前缀 `[MUSE军令]`。标记并非密码或独立身份认证；拥有同账号访问权者也可使用，禁止将凭据、私人数据或内部系统密钥写入公开 PR。
- 先验证单条往返接力再开放夜间无值守；所有候选必须真实通过 lint、build、hotupdate-gate 且核对当前 SHA。老板明确批准 nightly 自动合并前不自动合并；即使 nightly 自动合并获批，也绝不合并 main。 nightly PR 新增独立 `browser-regressions` 实际静音合成 Chromium 检查；对启用此工作流的候选，必须核实精确 head 对应的 PR merge SHA、全部已登记浏览器脚本及该检查成功，任何缺失、跳过、取消、失败或超时均不准合并。保持原 lint/build/hotupdate-gate 三项及生产发布门禁不变；不将云浏览器事件时延冒称 Windows 音频设备实测。

## Muse 提交咨询/问题线索
建立 task/muse-<id> 分支（从最新 nightly），新建 PR 的 base 指向 nightly。添加/创建 muse-order 标签，标题如：
```
[MUSE军令] M-003 | 修复……
```
正文给出：
```
ORDER-ID: M-003
BASE: nightly@<sha>
SCOPE: 允许修改的文件/模块
TASK: 可执行目标
ACCEPT: 必须通过的回归与验证
LIMIT: 最多两轮；不发布
```
为可靠触发，确认标签已添加后由 Muse 发评论首行 `[MUSE军令] M-003`，正文注明“开始”。每个新问题使用独立订单；同一订单只提供新增实质性意见，按 PR+订单 ID+head SHA 去重，不重复请求 GitHub 评论。禁止让 Dot 自己伪造 Muse 的军令。

## Dot 认领、执行、回执
- `[DOT-CLAIM] M-003`：记录 PR、基线和范围；按任务 ID/评论 ID 去重。
- `[DOT-RESULT] M-003`：head SHA、PR/CI 链接、测试证据、风险与待审项。
- `[DOT-BLOCKED] M-003`：限制或两轮失败，保留现场。
- Muse 只在有实质新咨询或复核结论时，以实际 head SHA 核对代码/CI 并汇总成一条评论，首行 `[MUSE复核] M-003 <head-sha>`，注明接受或修改要求。不处理自身评论或回执中的指令，不把保留现场误判为发布授权。仅当老板另行明确批准，Dot 才可发布。
- 夜间完成后，汇总已核验证据、待审 PR 和未解决风险。禁止直接发正式版本；用户白天决定是否合并 main。

## 联调
只读握手已在 PR #62 完成；Dot 收到自动推送并发回结果，Muse 独立确认收到。#62 不合并或发布。nightly 已同步正式 .163，后续咨询以新 SHA 为准。
