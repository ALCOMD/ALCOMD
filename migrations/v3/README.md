# v3 迁移工具

`alcomd-importer` 随完整 v4 产品安装，通过签名运行清单验证。用户手动选择来源目录后，导入器只读该目录，并通过 Core 现有业务接口新增记录。v3 替换升级仍由 Bootstrap 协调。

v3 派生模板只转换 Unity `2022.3.22f1` 的工程内容。模板和基底链都允许该版本时，导入生成一份独立模板。只允许其他版本的派生项保留在源目录，`inventory` 和 `export` 通过标准错误报告跳过数量。已经归档的独立工程保留其实际 Unity 版本。

先退出 v3.4.0，再向工具提供已确认属于该安装的绝对数据目录。源目录和项目保持原位。`inventory` 只输出记录数量。`export` 将摘要清单、原生状态和转换后的模板归档写入当前用户私有暂存父目录下一个此前不存在的目录。Bootstrap 核验桥接载荷和平台健康报告的签名，并协调数据暂存、Core 重开对账、提交和回滚。Windows 冻结更新器已验证原 v3 密钥签名交接。Windows 两种安装范围、Linux AppImage 和 DEB 已验证隔离原生数据提交。[M11 验收记录](../../docs/exec-plans/M11-v3-migration-and-zip.md#2026-11-24-windows-stable-双范围签名交接)

```text
alcomd-importer inventory --source-root <绝对的已确认源目录>
alcomd-importer export --source-root <绝对的已确认源目录> --output <绝对的新暂存目录>
```

使用 `--transfer-credentials` 可明确选择把支持的仓库认证请求头写入当前用户凭据库。导出文件只记录仓库是否配置过认证，以及已转移凭据的引用。省略该选项时，导出仍可完成。Core 导入含认证仓库的包时要求有效凭据引用，缺少引用会停止迁移。旧 MCP 令牌、授权、活动和技术日志均排除在数据包之外。实际清理须在 Bootstrap 提交点之后，按获批的具体实例清单执行。

冻结 v3 应用内发起的 Windows 当前用户替换升级在 v4 提交、安装激活和 Core 重开后，使用已核对的原 Inno 卸载器移除旧程序，并按持久清理记录删除能证明完整导入的本账号配置文件及指定的 WebView 缓存目录。账号没有旧资料目录时，v4 健康核对后也记录并移除已确认的旧程序及缓存。未知字段、未读取的 LiteDB 内容、未迁移的启动状态和跳过的模板保留在原资料目录；该目录非空时不删除。缓存目录以指定位置和记录的目录身份确认，清理时不跟随重解析点。中断后从原记录恢复，不重新猜测来源。全用户旧程序待相关账号迁移完成后再卸载；本轮没有真实旧实例或正式签名实包的清理验收。[清理范围与证据](../../docs/exec-plans/M12-full-product-distribution.md#2026-11-30-已批准的冻结版应用内更新清理范围)

`manifest.json` 记录 `state.json` 和每个模板归档的大小及 SHA-256。模板归档在迁移时转换成现行 `.alcomdtemplate` ZIP。目录记录见 `artifacts.toml`，原生包定义见 `schemas/`。

## Linux 产品桥接

下载并核对完整 v4 程序包和与它配对的签名迁移载荷。退出正在使用的 v3 和 v4 进程。用需要迁移资料的普通账号运行下列步骤。`DATA_PARENT` 是当前账号的绝对数据父目录，默认是 `${XDG_DATA_HOME:-$HOME/.local/share}`。`SOURCE` 是已经核实的 v3.4.0 资料目录。它和 `PAYLOAD` 都使用绝对路径。

AppImage 使用单独下载的桥接归档。先用发行者公布的公钥和分离签名验签整个归档，再解包到当前账号可控制的独立目录。冻结 v3.4.0 的原始镜像与更新归档中的镜像字节相同，两者均可作为旧版恢复源。`NEW_APPIMAGE` 使用当前账号拥有的目标目录，并选择与旧镜像不同的绝对路径。保留解包后的桥接目录直到迁移提交或回滚。

```sh
./alcomd-v3-appimage-bridge stage \
    --source-root "$SOURCE" --recovery-image "$OLD_APPIMAGE" --install-image "$NEW_APPIMAGE"

./alcomd-v3-appimage-bridge commit \
    --source-root "$SOURCE" --recovery-image "$OLD_APPIMAGE" --install-image "$NEW_APPIMAGE"
```

`stage` 在执行新镜像前核对整个镜像的编译期摘要、签名产品清单和配套迁移载荷，并从解包目录启动迁移准备，输出本机暂存核对信息。审阅后执行 `commit`，将同一镜像发布到所选路径、完成原迁移日志事务并启动新版。用 `./alcomd-v3-appimage-bridge rollback` 撤回提交点之前的暂存。Beta 归档在 `stage` 和 `commit` 均附 `--channel beta`。归档在打包时核对仍有效的签名更新声明，运行中的提交恢复使用已编译入引导器的精确摘要和同一签名载荷，可离线完成。

发行者在干净的签名 Linux 检出中组装独立归档，随后按发行流程对输出归档签名。

```sh
cargo xtask dist --target x86_64-unknown-linux-gnu --package-appimage-bridge \
    --source-sha "$SOURCE_SHA" --staging "$SIGNED_PRODUCT_RUNTIME" \
    --signed-bridge "$PAYLOAD" --bridge-channel stable \
    --bridge-appimage "$PRODUCT_APPIMAGE" --bridge-appimage-offer "$SIGNED_OFFER" \
    --bridge-appimage-health "$APPIMAGE_HEALTH" --bridge-output "$BRIDGE_ARCHIVE"
```

DEB 先用 APT 安装 v4，保留已经配置好的 v3.4.0 和原始 `.deb`。系统包安装和账号迁移分别执行。`V4_VERSION` 使用所安装产品的实际版本。

```sh
"/usr/lib/alcomd/runtime/$V4_VERSION/alcomd-bootstrap" bridge-linux-v3 --install-scope deb \
    --source-root "$SOURCE" --recovery-executable /usr/bin/alcomd3 --recovery-package "$OLD_DEB" \
    --destination "$DATA_PARENT/alcomd" --work-directory "$DATA_PARENT/.alcomd-v3-migration" \
    --staged-payload "$PAYLOAD" --channel stable
```

DEB 首次调用输出待核对报告并保留暂存。核对通过后，用同一命令追加 `--health-report` 和 `--health-signature` 对应的签名证明。提交点之前，可用配套 Bootstrap 的 `rollback-v3 --work-directory "$DATA_PARENT/.alcomd-v3-migration"` 撤回。撤回已部署的 DEB 或批准移除一个已核实的 v3 包时，由 APT 或 dpkg 处理。

现有迁移日志阻止普通 AppImage 和 DEB 首启在确认前创建空数据目录。需要重做时先将已完成回滚的日志归档到同一账号的私有目录。旧 AppImage、旧 DEB 和用户选择保存的独立新版 AppImage 都保持原位。

迁移器的自动化测试用合成 v3 配置、LiteDB 页和模板验证解析与原子导出。真实脱敏样本按 `fixtures/README.md` 采集和登记。LiteDB 页格式参考 [LiteDB v5 HeaderPage](https://github.com/litedb-org/LiteDB/blob/v5.0.21/LiteDB/Engine/Pages/HeaderPage.cs)、[BasePage](https://github.com/litedb-org/LiteDB/blob/v5.0.21/LiteDB/Engine/Pages/BasePage.cs) 与 [DataBlock](https://github.com/litedb-org/LiteDB/blob/v5.0.21/LiteDB/Engine/Structures/DataBlock.cs)。

## 外部 MCP 客户端配置预览

将需要核对的 v3 `gui-config.json` 和一个外部客户端配置复制到同一个隔离目录。命令使用明确传入的两个相对路径，并核对目录与文件身份。

```text
alcomd-importer preview-mcp-client --fixture-root <绝对隔离目录> --v3-gui-config <相对 gui-config.json> --client <codex|claude-code|cursor> --client-config <相对客户端文件>
```

冻结的 3.4.0 Windows 快速设置使用已保存的 `mcpHttpPort`、`127.0.0.1` 上的 HTTP MCP 和固定环境变量引用。预览只核对已知 `alcomd3` 项的精确字段，分别报告 `exactV3Transport`、`absent` 或 `unverified`。所有结果的 `ownershipVerified` 均为 `false`，因为手工配置也能复现相同字段。命令只读取隔离夹具并输出客户端和分类。修改外部配置、撤销仍由 v3 管理的令牌或清理旧实例须另外确认归属并获授权。[冻结的快速设置实现](https://github.com/ALCOMD/ALCOMD3/blob/4aa98ae4f18d42c10137278997180dbede991e88/vrc-get-gui/src/mcp_client_config.rs)

保留了同一份文件在冻结版快速设置前后的副本时，可在隔离目录准备精确删除旧条目的补丁。前置快照必须来自已核实的快速设置操作。工具检查前置快照中旧条目尚未出现、当前条目精确匹配冻结版，并核对余下字段与快照一致。预览输出 `planDigest`。用相同输入与 `--apply-plan <planDigest>` 应用。日志目录必须是夹具根的单层目录名。

```text
alcomd-importer patch-mcp-client --fixture-root <绝对隔离目录> --v3-gui-config <相对 gui-config.json> --client <codex|claude-code|cursor> --client-config <相对当前文件> --before-quick-setup <相对快速设置前快照> --journal <目录名>
alcomd-importer rollback-mcp-client --fixture-root <绝对隔离目录> --journal <目录名> --plan-digest <planDigest>
```

补丁保留其他条目与原有格式。事务目录保留回滚所需的原始字节。发生中断时使用同一摘要恢复，检测到外部更改时保留冲突文件及事务记录。实际用户配置需要独立实例证据和授权，新版 MCP 客户端使用 v4 的登记和凭据签发流程。

## 其他已发布来源的选择性导入

`select` 独立于 v3.4.0 直接升级。以下是各来源目前接受的类别。

| 来源 | `--source-root` | 可选类别 |
| --- | --- | --- |
| VCC | 用户数据根下的 `VRChatCreatorCompanion` | `projects`、`resources`、`settings`、`theme`、`templates` |
| 旧 ALCOM | 用户数据根下的 `ALCOM` | `projects`、`resources`、`settings`、`theme`、`templates` |
| 当前 vrc-get（ALCOM） | 默认 `VRChatCreatorCompanion` 数据根，其中模板位于 `vrc-get/templates/` | `projects`、`resources`、`templates` |
| ALCOMD3 2.1.0 Beta | 包含 `vrc-get/` 的 ALCOMD3 数据根 | `settings`、`theme`、`templates` |
| ALCOMD3 3.4.0 | 已发布版的本账号数据根 | `projects`、`resources`、`templates` |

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

正式 3.4.0 的选择性导入从 `settings.json` 和已检查点的 `vcc.liteDb` 读取项目及 Unity 登记，仓库只选择不含认证头的条目，本地包按既有目录登记。模板读取 `templates/` 与 `vrc-get/templates/`。它不导入默认项目或备份目录、设置、主题、凭据、外部 MCP 配置，也不卸载来源。当前 vrc-get 的新选择性入口同样过滤认证仓库，且不导入设置或主题。完整替换升级仍走独立 bridge。

模板归档导入默认在本账号 v4 资料根下使用按预览摘要确定的私有暂存目录；成功后按已确认的精确文件清理，中断或失败保留暂存供同一摘要重试。GUI 只需用户选择来源目录，不要求另选暂存目录。

登记使用独立业务事务和固定的幂等键。应用中断时已接受的新增会保留，可以用仍匹配的摘要继续。官方 VCC 和使用 VCC 共用目录的旧 ALCOM 已通过默认资料复验。专用 `ALCOM` 目录和 ALCOMD3 2.1.0 Beta 已通过按冻结源码独立构造的非空样本补验。直接升级的原生包继续限定 `sourceVersion` 为 `3.4.0`。[选择性导入记录](../../docs/exec-plans/M11-v3-migration-and-zip.md#2026-11-24-专用-alcom-与-alcomd3-210-beta-自制样本)

[冻结的选择性导入定义](https://github.com/ALCOMD/ALCOMD3/blob/4aa98ae4f18d42c10137278997180dbede991e88/vrc-get-gui/src/commands/environment/legacy_import.rs) · [冻结的旧数据根定义](https://github.com/ALCOMD/ALCOMD3/blob/4aa98ae4f18d42c10137278997180dbede991e88/alcomd3-app-paths/src/lib.rs)
