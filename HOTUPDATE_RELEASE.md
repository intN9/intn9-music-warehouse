# 热更新发布门禁（军令 02）

## 现有客户端兼容的 P0 流程

当前 Rust host 从五个指向 `main` 的镜像读取根目录清单与 HTML（host/src/lib.rs
中的 UPDATE_BASES），所以 **合并修改根目录热更新文件的 PR 本身就是发布动作**。
不得在老板/Muse 核证批准前合并。没有发布 bot、自动提交、自动合并或自动 Release。

1. 在任务分支修改 app-index.html。实际 payload 变化时提升
   `window.APP_VERSION`、`window.PATCH_ID`、`version.json.version`、
   `version.json.patch_id` 至比 main 更新的版本号；保留 min/base/max 等兼容字段。
2. 本地准备候选并检查，不是发布：

   ```sh
   python tools/pack_hotupdate.py
   python tools/check_frontend.py --base-ref origin/main
   python -m unittest discover -s tools -p test_hotupdate_pack.py
   node --test tools/playback_regression.test.cjs
   ```

   packer 使用 LF 规范化后的解压 HTML 原始字节计算 SHA256，保持现有 manifest
   元数据，只更新 sha256。先完整生成 HTML gzip、zip（内含同一清单/HTML/gz）、
   宣传页 gzip，再在本地最后替换 manifest。LF 保持一致，否则 raw HTML
   fallback 与 manifest hash 会不符；Ubuntu gate 将拒绝 CRLF blob。
   这些输出要一起提交到同一个任务分支 PR：
   app-index.html、app-index.html.gz、index-update.zip、index.html.gz、
   version.json（若修改宣传页，也包括 index.html）。
   禁止先把清单直接推上 main 等 bot 补包。

3. PR 的 build-windows workflow 在同一候选 SHA（github.sha，PR 合并预览提交）
   执行 lint（原 check_frontend + pack/playback 回归 + clippy）和 build（原 Rust
   单元测试、Windows Tauri 构建与产物大小/hash 冒烟）。hotupdate-gate 仅在
   lint/build 都 success 时，重新检查该 SHA 的版本/哈希/全部产物、与 base
   SHA 的单调版本关系，然后在独立临时目录按相同候选 SHA 重建并复验。
   任何一个前置失败、跳过或取消，gate 不能通过。CI 没有写入 main 的权限和步骤。
   gzip 头明确固定 filename/mtime/OS；同一 zlib 运行时重打包可复现，
   不同 zlib 版本的压缩字节可能不同，因此 CI 分别验证原提交和重打包的
   manifest/HTML/gz/zip 内容一致性，不错误要求不同压缩器的字节流完全相同。
4. 由 Muse 核对测试证据、老板验收同意后才合并这一最新 head/base 的 PR。
   merge 前核对实际将合并的内容与经过测试的 merge preview 一致，main 或 PR
   新提交须重新测。在同一次 Git ref 更新中发布已经齐套的所有文件与清单，
   仓库层面没有“新清单+旧 payload”的第二次提交窗口。不能通过 PR SHA
   后再替换产物，不能单独推 manifest。
5. **仍待批准**：GitHub 分支保护现在未启用；要技术性拦截管理员绕过流程或
   过期 PR 检查，需启用无 bot bypass 的 required PR/status checks/up-to-date
   规则，详见 .github/BRANCH_PROTECTION.md。CI 不能强制 GitHub 拒绝直接写 main。
   main push 的 CI 仅事后检查。镜像/CDN 仍可能独立缓存响应，不具备跨文件分布式
   原子性；已带正确 sha256 的新清单可让现有 host 拒绝错 payload，但不能
   保证旧清单（缺 hash）或恶意同源篡改的安全性。

## 现有二进制与本轮边界（不发完整包）

当前 host 的 validate_update_payload 会拒绝**存在的**错误 sha256；新增清单
sha256 不需要重编译现有 host。它目前对缺 sha256 的旧清单兼容放行，
下载文件 APP_VERSION 与 remote_version 不一致仅记录日志。不能通过 HTML
热更新把宿主中的校验分支改成严格拒绝，也不能让旧 host 改读新的固定提交 URL。
本 PR 不修改 Rust host，不构建/发布完整包；严格客户端行为为如下后续方案。

## 下一条军令再实施的完整包 host 方案

目标：让 manifest/payload 验证成为写盘前不可绕过的硬条件，并把发布来源
绑定到已核准候选的不可变内容。需要新 Rust host / 完整安装包；旧安装版只有
manifest hash 的有限保护，不能声称严格拒绝缺失哈希或版本号冲突已生效。

- **格式与信任**：发布带 schema/version/patch_id/sha256/固定候选 Git SHA
  （或内容寻址 payload URL）的签名 manifest。校验可信公钥签名，并要求
  version、patch_id 相等，应用兼容范围有效，sha256 严格有效且存在；
  哈希保证完整性，签名才提供来源真实性。保留单独的可控升级路径，
  不为缺签名/缺哈希自动回退到宽松下载。
- **check/apply 同一候选**：fetch_remote_manifest 验证后返回不可变候选
  ID + manifest digest；update_apply 仅使用该已确认候选及其固定 commit/URL，
  重读时也必须匹配 digest。不能从镜像分别取最高版本清单和任意活动 main 文件。
  若某镜像失败只换同 SHA/内容寻址 URL 的镜像，验证失败则安全拒绝。
- **严格 payload**：validate_update_payload 接收可信清单及当前版本，
  严格解析唯一/一致的 APP_VERSION 与 PATCH_ID，要求二者都等于 manifest；
  sha256 必须匹配实际解压后字节，大小/标记/格式/单调约束仍保留。
  在 update_apply 调用处把当前 version mismatch 的日志分支改为返回错误，
  不允许未经校验的 buf 进入 write_update_atomically。
- **激活与回滚**：先写同目录临时文件、fsync，再原子替换；保留上一个
  已确认可用版本，只有真实 core/bootstrap/host 握手通过才确认启动成功。
  掉电或启动失败恢复上一个已校验版本，不让坏 payload 影响原音乐库。
  签名 manifest 的向前回滚版本策略需要专门测试，不能简单降低版本。
- **服务端迁移**：发布候选 SHA 下的不可变 payload + manifest，CI 验证后在
  受控最终发布步骤切换活动签名清单（pointer）。在新版 host 覆盖率足够前，
  继续提供本轮兼容的 main 同一提交产物，但告知历史客户端的受限保护。
  不需要为了开启此方案而现在发包；等 Muse/老板批准后另外开 host PR 和完整包验收。

### 完整包验收用例（待批准实施）

- 合法同签名/版本/patch/哈希的候选更新成功；
- 缺失/空值/错误 hash、签名错误、非法/缺失/重复冲突的版本和 patch ID；
- 清单 .164、镜像 payload .163，或检查 .164 后 apply 变 .165；
- 镜像局部失败、缓存交叉、回滚/待激活版本、防重放；各失败场景须保留原文件和旧库；
- Windows WebView2 真机升级、故障恢复、静音默认；测试使用隔离数据。
