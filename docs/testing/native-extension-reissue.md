# 原生扩展候选的隔离构建与同版演练

2026-12-13 更新了 Discord 的运行条件、Windows 本地候选和索引。当日候选的运行条件已由 12 月 21 日的验证取代。以下 12 月 12 日的测试记录对应当时的候选。最新验证见[生命周期记录](native-extension-system.md)。

2026-12-12，在 Windows x86_64、Rust 1.97.1、Python 3.14.10 上完成两款 0.1.0 的本地构建、校验和索引替换演练。两个公开发行页、标签、附件和网站均保持原样。旧包仅用于核对摘要及根清单，没有启动旧程序或打开用户资料。

## 证据范围

| 检出 | 本地修改所基于的提交 | 结果 |
| --- | --- | --- |
| ALCOMD | `fa7bfab3c310c93f31641d1b8805d0d73c74dc71` | 包内容检查、临时 State1、隔离 Core 及本地重发演练 |
| Template-Extension-Listing-Rebuild | `2d6cdb89a3b0fe9b605c3ba9e8638a08d9bf1281` | 40 项测试通过。构建并校验入门包、两份演示索引及站点前端 |
| ALCOMD-VRChat | `854c65916d3139eb248a3e8cbc6c7d8f9b8110e6` | 2 项测试通过。重复构建字节相同，拒绝附件内的额外程序 |
| ALCOMD-Discord-Presence | `f51f8d048b059bbd24873e187c8bd1399c79d48b` | Windows 后端 5 项测试、打包 3 项测试和三个目标的 Clippy 均通过 |

各检出的改动均未提交，上表列出基线。实际校验对象由[完整摘要清单](native-extension-reissue.json)固定。每一行记录扩展 ID、版本、原发布页、在线源地址、新索引和两组三件附件的 SHA-256。另记录解压内容树摘要。三件附件的名称依次为 `<包名>-0.1.0.alcomdextension`、`<包名>-0.1.0.package.json`、`SHA256SUMS.txt`。

| 发行页 | 原始 ZIP SHA-256 | 本地候选 ZIP SHA-256 |
| --- | --- | --- |
| [VRChat Resources 0.1.0](https://github.com/ALCOMD/alcomd-vrchat-resources/releases/tag/v0.1.0) | `bab4beab1dbf2d83d2855f50ba0479e8161c630f40de6419abbb4ec91bf687d9` | `561be0aad2de7f1a7d4da638d4d86e3d704eb9a3646e76b99012b25ce110f9c1` |
| [Discord Presence 0.1.0](https://github.com/ALCOMD/alcomd-discord-presence/releases/tag/v0.1.0) | `63e134ed1a9dbf1faa00d5402c37af55ba46ab1c995f5347950dbe17a638f27e` | `f9821ec9ef96dd18420686916fb03ab666539ad0005197a96195ac3bd37d4ffe` |

### T01 和原生进程

- VRChat Resources 只含根清单、资源目录和六个模板。独立仓构建校验源素材摘要、两个仓库和六份模板。主仓 `independent_vrchat_package_enables_in_isolated_core_without_client_transport` 从空资料安装真实本地包。初始停用，启用时登记两个仓库和六份模板，运行状态保持停止。停用后撤下扩展登记。附加未声明程序的隔离副本被拒。Store 另用合成声明检查资源位置、更新和用户自加内容。
- Discord Presence 本机候选只含 Windows x86_64 常驻程序和设置页。测试核对原生程序与包内文件相同，向标准输入发送带 32 位小端长度的 JSON 帧，用空 Unity 会话模拟 Core 返回。握手、中文设置页打开、保存、刷新、关闭、正常停止、重启读取原设置及输入流结束退出均通过。无活跃会话时没有发起新的 Discord 连接。单元测试覆盖默认隐私字段、文案长度、分片帧、应答编号和清除活动。没有连接真实 Discord 客户端，未验证实际在线展示。
- Linux x86_64 与 macOS aarch64 执行交叉 Clippy，未在目标系统启动程序。Discord 工作流分别构建三个目标，合包后才允许发布。单平台本地预览不能作为完整发行包。两款扩展的列表工作流均要求 `ALCOMD_LISTING_REVISION` 指向已复核的 40 位模板提交。本轮没有设置远端变量或运行托管 CI。

### T06 受管依赖安装

主仓的 [VPM 集成测试](../../crates/alcomd-testing/tests/m7_vpm_semantics.rs) 使用独立临时项目、临时 State1 和本机回环下载服务。每次先预演安装，再在已确认的归档下载中暂停并修改项目。恢复下载后通过实际 Core 包事务检查结果。

| 下载暂停时的操作 | 实测结果 |
| --- | --- |
| 修改已锁定依赖的 `package.json`，保留标识与版本，只改变其依赖声明 | 任务以 `plan_stale` 失败。VPM 清单和用户修改保持原样，计划中的新包未写入。 |
| 切换项目收藏 | 安装成功。保留收藏，登记修订和内容修订按顺序推进。 |
| 在 `Assets` 下增加无关文件 | 安装成功。原锁定包、新包及新增素材均保留。 |
| 改 Unity 版本并刷新项目，随后还原文件字节 | 即使文件内容还原，已推进的内容修订仍使计划失效。 |

运行 `cargo test --offline --locked -p alcomd-testing --test m7_vpm_semantics`，34 项通过。`alcomd-vpm` 单元测试使用同一构建产物，196 项通过，3 项既有代理测试默认忽略。初次运行遇到 Windows 沙箱临时路径过长，改为工作树的 `target/t06` 临时目录后复查，目录内硬链接测试需要可创建硬链接的执行环境。并发的备份恢复测试曾遇到文件访问被拒绝，最终以 `--test-threads=1` 串行验证。

该验证覆盖核心受管安装。普通包依赖快照按项目、Unity 版本、清单、目录身份和依赖元数据计算。扩展在 Core 之外自行写入的文件不属于本次事务的恢复范围。

### T18 同版重发

1. 使用 `gh release view` 和 `gh release download` 只读取得两款原始发行附件，逐个比对 GitHub 返回的六份摘要。脚本后续只从本地读取。旧安装状态由空库合成，仅引用冻结的身份与摘要。
2. 在临时目录保存原始快照，撤下模拟索引。分别在替换 ZIP 和独立清单后中断，两种混合附件均未通过，索引保持不可用。回置全部原件后重新比对快照，再替换三件附件。
3. 独立仓校验三件套，列表工具从本地归档和原网址重建站点。核对安装页地址、索引、清单字节和 ZIP，确认旧缓存无法匹配新摘要后再恢复模拟索引。
4. 主仓使用实际包校验器检查两份候选并解压到独立目录，重算清单和内容树摘要。Store 测试分别模拟全新安装、已有登记和卸载留痕。旧决定无法提交新计划，新计划重新确认后可在空库安装。已有登记或留痕均拒绝同版换包，原登记与资料关联保留。

这一轮验证发布资料和冲突处理。**未决定和执行真实旧资料处置，T18 不能整体标为通过。** 正式发布仍需重新核对三平台候选、全部摘要、已安装与卸载用户的资料保留方案、实际索引切换和失败恢复，并单独获得发布授权。

## 复现

将各自的三件附件按完整扩展 ID 分目录放入两个本地证据目录。默认原件在 `target/extension-release-evidence/<ID>/`，本地候选在 `target/extension-release-verify/<ID>/`。文件均未纳入版本控制。在主仓执行下列命令，`--repos` 指向上表三个独立检出的父目录。

```powershell
python -B scripts/test-extension-reissue.py --candidates target/lifetime-discord/candidates --repos '<独立检出父目录>'
```

可用 `--previous`、`--candidates` 指定其他证据目录。脚本要求已有本地 Rust 依赖缓存。只在临时目录中复制并替换附件，调用两个独立仓的 `verify` 和模板的本地 `--catalog` 模式，再运行 `alcomd-extensions` 的 `check_paired_release_assets` 与 `alcomd-store` 的 `reissue_digests`。它不启动包内的程序。真实 Core 启停另以纯资源包执行。

```powershell
$env:ALCOMD_VRCHAT_TEST_PACKAGE = (Resolve-Path -LiteralPath 'target/extension-release-verify/com.vrclearn.alcomd-vrchat-resources/alcomd-vrchat-resources-0.1.0.alcomdextension').Path
cargo test --offline --locked -p alcomd-core --bin alcomd-core independent_vrchat_package_enables_in_isolated_core_without_client_transport -- --ignored
```

重建候选时，VRChat Resources 使用 `python -B tools/build.py --release-dir <新目录>`。Discord Presence 先以 `cargo build --release --locked --manifest-path backend/Cargo.toml` 构建，再以 `python -B tools/package.py --binary windows-x86_64=<程序路径> --release-dir <新目录>` 组装。本轮独立 Rust 构建使用与主仓共享的目标目录。重建后如任一摘要改变，脚本会停止，新的候选需要重新核对。
