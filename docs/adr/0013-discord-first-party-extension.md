# ADR: Discord 第一方扩展

- 状态：Accepted
- 日期：2026-08-14
- 修订：2026-12-12

## 背景

Discord 是第一方扩展，同时作为组织维护的第三方扩展开发示例。示例需要能从独立仓库通过公开合同构建、安装和运行。


## 决策

扩展显示名为 **ALCOMD Discord Presence**，仓库为 `ALCOMD/alcomd-discord-presence`，包 ID 为 `com.vrclearn.alcomd-discord-presence`。设置、隐私过滤、Discord IPC 协议、连接与重连、Rich Presence 更新和清除，以及扩展的后台业务都由该仓库实现。

扩展由独立仓库发行，用户通过标准扩展入口自行安装。在线安装使用 [单扩展源 v1](../../specs/extensions/source-v1.md)。ALCOMD 安装包不包含 Discord 扩展，首装不预装。来源、版本和摘要按通用包规则校验。真实发行须单独授权。

ALCOMD 主仓维护项目与 Unity 的通用用例和原生扩展生命周期。Discord 使用与第三方相同的包、页面和接口，按需启动。用户开启状态显示后，程序跟随 Core 并直接连接 Discord。关闭状态显示后清除活动，恢复按需运行。

## 结果

扩展用 `unity.sessions.current` 查询编辑器数量和当前项目会话，独立处理 Discord IPC、断线恢复和状态清理。窗口关闭后继续运行，停用或卸载时停止通信。

当前验收见[原生扩展 T13](../exec-plans/native-extension-system.md)，原有版本的证据见 [M9 记录](../exec-plans/M9-discord-first-party-extension.md)。
