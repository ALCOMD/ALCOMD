# Discord Presence

源代码、目标程序和发行包由独立项目 [ALCOMD-Discord-Presence](https://github.com/ALCOMD/alcomd-discord-presence) 管理。此目录只说明主产品与扩展的边界，不参与主程序打包。

Discord 使用公开的[原生后端协议](../../../specs/extensions/native-protocol-v1.md)和 GUI 语义页面。启用后由 Core 管理常驻实例，关闭 GUI 不会停用扩展。扩展自己处理 Discord 连接、状态内容和隐私设置。产品不内置它的业务逻辑或专用通道。

当前候选平台、进程测试和隔离打包证据见[重新发行演练](../../../docs/testing/native-extension-reissue.md)。本地候选并未替换公开发行物。
