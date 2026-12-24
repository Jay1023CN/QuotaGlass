# Mac 独立更新器（待真机验证）

基线：`v0.5.0` / `335ac86050e0ec3c1702e73438880ac45adb7f11`。补丁不改 Windows、WidgetKit、布局、节日动效、额度和预测算法。

- 仅接受正式 `macos-vMAJOR.MINOR.PATCH`，正确数值比较，忽略 Windows、混合标签、草稿、预发布。资产名 `QuotaGlass-macos-arm64.zip` 或 `QuotaGlass-macos-x64.zip`，内含 `QuotaGlass.app`，GitHub digest 必须存在。旧版识别的 `QuotaGlass-macOS-*` 资产名称严禁用于此版，防止旧更新器自动替换。发布者负责提供中文 release body。公开 repo 使用匿名 GitHub API，私有 repo 可选使用现有 `gh` 登录，绝不读取或输出 token；无权限时打开手动发布页。自动检查持久化 12 小时节流。
- 已签署当前应用只接受同一 Team ID 并满足当前 designated requirement 的候选。如果是临时签名，仍须用户明确确认，不能无人值守。SHA-256 仅验证资产内容，不证明发布身份。正式签名切换必须走手工可信安装。
- 助手须先验证真实父进程执行路径、同级私有 UUID 目录、所有者和非符号链接，并核对助手与现有程序一致；原子交换仅在旧进程退出之后，由复制的现有版本 helper 在本地执行。旧版本保留于同卷私有 `.quotaglass-update-*` 目录，新版在主线程完成本地界面初始化且再运行 8 秒后写版本就绪标记。额度源离线或 Node 不可用不构成启动失败。新版启动失败或 30 秒内无就绪标记，终止候选、原子回滚再启动旧版。硬断电或 helper 被杀时可能需要人工恢复：同卷隐藏目录保留旧版本，不应删除；先比较内部和外部 Info.plist 版本确认哪一个是旧版。若 swap 自身失败，不生搬硬拷。不是完整的跨崩溃事务恢复保证。
- 尽量先手工安装包含本补丁的第一版：原 v0.5.0 自带的旧更新器不能被本补丁追溯保护。

## 发布前必测（独立 Mac 测试用户及测试仓库，不能用生产资产）

```bash
swiftc macos/UpdatePolicy.swift tests/macOSUpdatePolicy.swift -o /tmp/quotaglass-policy-test && /tmp/quotaglass-policy-test
bash -n macos/build.sh
bash macos/build.sh
codesign --verify --deep --strict build/QuotaGlass.app
npm test
```

必须验证：独立 macos 标签和 x64/arm64、草稿和预发布忽略、12 小时节流、未登录 gh 的手动链接、私有 gh 登录可列表下载、合法中文日志、无 digest/错 digest、错误 App ID 或架构、同 Team ID 合法签名与不同 Team ID 拒绝、临时签名每次明确确认、撤销后无残留；同卷安装模拟版本、旧进程延迟退出、候选启动崩溃/超时/正常离线启动、磁盘无空间/无权限、重启或 helper 被杀保留备份，安装成功后新 app 存活且不丢原布局和 Widget，运行时检查内存、CPU及体积变化。

本次仅 Dot Linux 上执行已有 Node 回归（19/19）及 bash 语法检查。未安装 Swift/AppKit/Security 的平台工具链，因此 Mac 编译、签名、真实安装/回滚仍待上述验收；禁止当前直接合并或发版。
