# 手动来源导入

普通 v4 中的 `alcomd-importer` 提供手动 `select` 预览与确认，支持 v3、ALCOM、VCC。来源目录只读，业务写入通过 Core 现有用例完成。重复对象跳过、冲突保留 v4，手动导入不卸载或清理来源，也不执行替换升级。

ALCOMD3 3.5.0 的自动替换迁移在原 v3 仓库中实现：一次性交接程序负责旧资料转换、恢复和已批准的旧实例清理；v4 的独立产品桥接仅安装普通 v4 和初始化现行资料。普通 v4 产品及其安装器没有自动迁移入口。旧自动来源工具、旧专用 Bootstrap 和外部 MCP 清理夹具已经移出本目录；迁入原 v3 仓库的断言继续验证原功能与安全边界。[获批交接合同](../../docs/exec-plans/M12-v35-handoff-contract.md)

现行初始化 DTO 的 Schema 位于 `specs/installation/`，不携带来源版本或旧格式标签。以下只描述手动导入支持的类别。

| 来源 | `--source-root` | 可选类别 |
| --- | --- | --- |
| VCC | 用户数据根下的 `VRChatCreatorCompanion` | `projects`、`resources`、`settings`、`theme`、`templates` |
| 旧 ALCOM | 用户数据根下的 `ALCOM` | `projects`、`resources`、`settings`、`theme`、`templates` |
| 当前 vrc-get（ALCOM） | 默认 `VRChatCreatorCompanion` 数据根，其中模板位于 `vrc-get/templates/` | `projects`、`resources`、`templates` |
| ALCOMD3 2.1.0 Beta | 包含 `vrc-get/` 的 ALCOMD3 数据根 | `settings`、`theme`、`templates` |
| ALCOMD3 3.4.0 / 3.5.0 同结构资料 | 已发布版的本账号数据根 | `projects`、`resources`、`templates` |

先预览并审查所选类别的摘要，再传入该次输出的 `planDigest` 确认执行。预览只读取所选来源及类别。应用前按同一来源和类别重算摘要，匹配后连接当前系统用户已经运行的 Core。

```text
alcomd-importer select --source vcc --source-root <绝对源目录> --category projects
alcomd-importer select --source vcc --source-root <绝对源目录> --category projects --apply-plan <planDigest>
alcomd-importer select --source alcomd3-beta --source-root <绝对源目录> --category theme
alcomd-importer select --source alcomd3 --source-root <绝对源目录> --category resources
alcomd-importer select --source vrc-get --source-root <VRChatCreatorCompanion绝对目录> --category templates
```

- `projects` 从 `settings.json` 和存在时的 `vcc.liteDb` 读取项目及 Unity 登记。已有项目登记保持原样。对本次新登记的项目保留受支持的收藏及显式 Unity 启动参数。登记时间与安装信息由 Core 根据验收时间和实际文件记录。
- `resources` 登记 `settings.json` 中的无认证仓库和本地包。源仓库带认证时，此类别拒绝执行。
- `settings` 按当前修订更新在源中识别到的语言、全屏、VCC 链接、动效、备份压缩和默认 Unity 参数。VCC 与旧 ALCOM 的 `settings.json` 还可提供预发布包显示、默认项目目录和备份目录。
- `theme` 按当前修订更新外观模式。`settings` 和 `theme` 均保留导入字段之外的设置。
- `templates` 从 VCC 的 `Templates/` 工程目录或旧 ALCOM、Beta 的 `vrc-get/templates/` 导入。只登记当前 Core 支持的模板，已有不同内容的同标识模板保留原样。存档模板 Apply 需要提供源目录之外的 `--staging-directory <绝对目录>`。重试复用该目录和原摘要，等任务结束后可清理转换副本。

正式 3.4.0 的选择性导入从 `settings.json` 和已检查点的 `vcc.liteDb` 读取项目及 Unity 登记，仓库只选择不含认证头的条目，本地包按既有目录登记。模板读取 `templates/` 与 `vrc-get/templates/`。它不导入默认项目或备份目录、设置、主题、凭据、外部 MCP 配置，也不卸载来源。当前 vrc-get 的新选择性入口同样过滤认证仓库，且不导入设置或主题。自动替换升级由 3.5.0 的一次性交接程序发起。

模板归档导入默认在本账号 v4 资料根下使用按预览摘要确定的私有暂存目录；成功后按已确认的精确文件清理，中断或失败保留暂存供同一摘要重试。GUI 只需用户选择来源目录，不要求另选暂存目录。

登记使用独立业务事务和固定的幂等键。应用中断时已接受的新增会保留，可以用仍匹配的摘要继续。官方 VCC 和使用 VCC 共用目录的旧 ALCOM 已通过默认资料复验。专用 `ALCOM` 目录和 ALCOMD3 2.1.0 Beta 已通过按冻结源码独立构造的非空样本补验。这些历史导入样本不代表新自动交接的验收结果。[选择性导入记录](../../docs/exec-plans/M11-v3-migration-and-zip.md#2026-11-24-专用-alcom-与-alcomd3-210-beta-自制样本)

[冻结的选择性导入定义](https://github.com/ALCOMD/ALCOMD3/blob/4aa98ae4f18d42c10137278997180dbede991e88/vrc-get-gui/src/commands/environment/legacy_import.rs) · [冻结的旧数据根定义](https://github.com/ALCOMD/ALCOMD3/blob/4aa98ae4f18d42c10137278997180dbede991e88/alcomd3-app-paths/src/lib.rs)
