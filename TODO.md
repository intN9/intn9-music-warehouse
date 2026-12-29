# 工程债清单（2026-12-29 外部审查 P0-P3）

## P0 可信度
- [x] 真源码入库（Tauri/Rust/插件），CI 引用路径齐全
- [x] EMBEDDED 演示数据剥离：公开前端 meta 全 0、physical 空，见 ANNOTATIONS.md
- [x] 热更新 SHA256 校验 + 防回滚 + 原子写入（host validate_update_payload）
- [ ] CI 首次真跑转绿后，用 CI 产物发 Release（仓库源码 ↔ 下载包可核对）
- [ ] SignPath 批准后配 secrets 启用签名步（骨架已在 workflow，默认跳过）
- [ ] 热更新 Ed25519 签名（哈希防损坏/错配，签名才防镜像整体攻陷）

## P1 工程债
- [x] localStorage 大数据 safeSet 容量保护
- [x] 关键 fetch 超时（ann/album-meta/my-ann/search-online/update-check）
- [x] CI 加 cargo test / clippy（只报告）/ 前端语法+gz 一致检查 / 构建冒烟
- [ ] 前端拆 ES 模块 + Vite（单文件 440KB/14 script 块，产物与源码分离）
- [ ] innerHTML 118+ 处统一安全模板/DOM API（现靠 esc() 人工处处记得调）
- [ ] fetch 全量统一封装（超时/重试/401 处理），现余约 28 处裸 fetch
- [ ] clippy 存量警告清零后 CI 改 -D warnings

## P2 体积与性能
- [ ] 仓库历史大文件清理（旧 index.html 20MB 等进 git 历史，需 filter-repo + 强推，单独决策）
- [ ] 专辑墙虚拟滚动（6166 张量级列表）
- [ ] AI 批量标注：并发限流/断点续传/可取消/失败重试/token 预估

## P3 文档与运营
- [x] README 下载指向最新版、版本号说明、AI 构建声明
- [x] CHANGELOG / PRIVACY / issue 模板
- [ ] 真实截图/架构图补进 README
- [ ] 插件接口规范独立成文（现 PLUGIN.md）
