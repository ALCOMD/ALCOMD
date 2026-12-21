# ALCOMD CLI contract v1

状态：M5 已发布命令面的生产实现与本地验收已完成（2026-08-24；等待最终 Hosted CI 与人工验收）

本合同只定义 `alcomd` 的公共进程行为。CLI 永远是
`alcomd -> alcomd-client -> RPC -> alcomd-application` 的适配器，不读取 `state.db`、项目、
repository、package cache 或备份文件，也不直接启动 Unity。命令只有在对应 daemon
capability 已真实实现时才可进入 help；合同中存在名称不等于后端已经可用。

`package install` 和 `package upgrade` 默认建议省略 `--version-range`，由 Core 推荐兼容版本。指定范围时，Core 在范围内选择。安装、升级和降级均可用 `--repository-id` 或 `--user-package-id` 指定一个来源。两个参数互斥。省略来源时由 Core 选择。

手动安装、升级或降级时，可用 `--allow-unity-incompatible` 为本次操作的目标包版本启用 Unity 兼容性例外。安装和升级须同时提供精确选择器，例如 `--version-range "=1.2.3"`。降级使用位置参数指定版本，例如 `1.2.3`。依赖包仍按项目的 Unity 版本检查。

`operation list`、`project list`、`repository list`、`repository packages` 可将上一页的 JSON `nextCursor` 原样传给 `--cursor`。任务列表的游标包含时间和任务 ID；`--active-only` 选择活动任务，续页时沿用相同筛选。

`settings get` 读取完整设置及修订。`settings update --expected-revision <revision> --update <JSON>` 使用同一份 Core 部分更新合同。JSON 只需包含要修改的字段，例如 `{"packages":{"showPrerelease":false}}`。修订冲突时重新读取设置，由调用者确认新的修改。回执不明时也可通过读取核实已保存的值。

权威 machine-readable 工件：

- `alcomd-v1.schema.json`：machine output、stream record、退出码与全局选项。
- `command-catalog-v1.json`：已发布的命令和 alias。只列出已有真实 daemon capability 的入口。
- [ZIP 备份与恢复命令](backup-commands-v1.json)定义 `backup create` 和 `backup restore` 的参数、确认及任务回执。

## 客户端连接

`client list [--kind native|ai]` 查询 Core 的客户端目录。返回已知客户端和当前连接状态，离线客户端仍保留在目录中。

`mcp transport [--limit N]` 查看 STDIO、HTTP 和 HTTPS 连接。通过观测者 ID 对应传输类型，连接行含连接 ID、当前阶段及可用的客户端名称。`mcp runtime [--limit N]` 查看 Core 侧仍活动的 MCP 调用和连接。两个命令均为只读查询。

## 输出模式

`human` 是默认模式；`--json` 与 `--ndjson` 互斥。

| 模式 | stdout | stderr |
|---|---|---|
| human | 最终结果 | progress、warning、diagnostic、确认提示与 fatal error |
| JSON 成功 | 恰好一个 `result` document | 空；不得混入普通日志 |
| JSON 失败 | 空 | 恰好一个稳定 `error` document |
| NDJSON | 每行一个带 `type` 的完整 JSON record | 非结果 diagnostic/log；不得混入 NDJSON |

NDJSON Operation follow 可依次输出 `operation`、`progress`、`event`，最后输出 `result` 或 `error`。
stream 尚未开始时发生的 CLI/transport error 写 stderr；stream 已开始后的终态错误是 stdout 最后一条
`error` record，随后非零退出。所有模式遇到 broken pipe 必须有界退出且不得 panic。

`--quiet` 只抑制非错误 human progress/diagnostic；不抑制最终结果或 fatal error，也不改变 JSON/
NDJSON。普通日志不得污染任何 machine stdout。

## 退出码

| code | 语义 |
|---:|---|
| 0 | success |
| 1 | command、domain 或 Operation failure |
| 2 | CLI usage / argument error |
| 3 | 显式 partial-success batch result |
| 130 | 本地 CLI interrupted/detached |

稳定 RPC/CLI `error.code` 是机器分类来源；不得为每个 error.code 分配 shell code。

写入可能已提交但没有收到可验证的回包时，CLI 报告 `write_outcome_unknown`。
支持幂等恢复的命令可显式用原命令、参数及 `--idempotency-key` 重试。CLI 不自动重发写入。

包变更的预演和应用在同一命令中执行时，若 Apply 回包丢失，使用原计划 ID 恢复应用。人类可读错误会显示该 ID，JSON 和 NDJSON 从 stderr 的错误文档读取 `error.data.planId`。执行 `package apply-plan <PLAN_ID> --idempotency-key <原键> --yes`，复用原计划 ID 和原幂等键。

## 交互、Plan 与 Operation

- 非 TTY 永不读取确认；stdin EOF 永不重试或等待。`--json`/`--ndjson` 总是 non-interactive。
- 需要确认的 mutation 未带 `--yes` 时立即返回 `confirmation_required`（exit 1）。
- `--yes` 只跳过已经冻结的用户确认，不绕过 permission、revision、Unity writer gate、Plan stale、
  source revalidation 或安全检查。
- `--dry-run` 对有 Plan 的 mutation 只创建并返回 durable immutable Plan，不 Apply；允许 Plan row，
  但不得产生外部 filesystem/business mutation。
- mutation 返回 Operation 时默认 follow 到终态；`--no-wait` 在接受后立即返回 OperationId。
- Ctrl-C/SIGINT 发生在确认或 Operation 创建前时以 130 退出且不产生 mutation。OperationId 已产生后
  只 detach，输出该 ID，以 130 退出；daemon Operation 继续运行。业务取消必须显式调用
  `operation cancel`。

`project create <target-parent> <name> --unity-version <version> --idempotency-key <key>` 默认直接创建项目。
选用模板时同时提供 `--template-record-id <uuid>` 和 `--template-revision <revision>`。两者可从 `template list` 的同一条记录取得。
命令直接接受任务，支持 `--no-wait`，不接受 `--dry-run`。

`project migrate-unity` 将受支持的 2022 Avatar 或 Worlds 迁移到 Unity `6000.0.67f1` 时，默认复制到同级目录 `<原工程名>-Unity6`。`--copy-name` 可指定副本目录名。`--in-place` 在原目录执行，确认前应先备份。`--dry-run` 在副本模式返回 `sourcePlan` 和 `copyPlan`。确认执行后，CLI 等待复制成功，读取副本项目 ID 并重新制定迁移计划。结果中的 `copy` 保存复制回执，`migration` 保存迁移结果或 `--no-wait` 请求的任务回执。跟踪已接受的复制或迁移任务时，CLI 遇到临时读取错误会重新连接，继续查询原任务 ID。若迁移失败，副本保留，可通过任务列表读取复制结果，在该副本上重新计划。按 ID 执行 `project apply-unity-migration` 时，Unity 6 路线需要 `--copy-operation-id` 对应已完成的副本，或用 `--in-place` 确认原地写入。内容经 Unity 6 上传后，再次更新同一内容需要 Unity 6。

## completion

`completion <shell>` 只根据静态 command tree 向 stdout 输出 script，不连接/启动 daemon，不访问
数据库、网络、repository 或项目。dynamic completion 后置。`clap_complete` 尚未获批，生产实现若
需要它必须先提交精确依赖审批。

## 首发合同

正式发布前 CLI 合同编号固定为 1。变更命令、参数、退出码或输出格式时，同步改写命令目录、调用方和测试。CLI 只接受当前命令树和参数定义。

`package apply-plan`、`project apply-copy`、`project apply-delete-directory` 和 `project apply-unity-migration` 接受原预演返回的 planId、`--idempotency-key` 和 `--yes`。按 ID 执行时，`--yes` 明确确认已审阅原预演，各命令的一体化预演流程仍可交互确认。包候选与包计划的 `--expected-content-revision` 取 `project get` 返回的 `project.contentRevision`。Core 根据原包计划的内容修订复验执行条件。复制与删除可选择传入 `--expected-revision`，Core 核对原计划绑定的登记修订。历史预演的业务细节可在 `logs read` 的对应计划行查阅。

扩展安装和更新使用一条命令。下面是本地安装、从本地包更新，以及指定在线来源和版本安装的示例。

```text
alcomd extension install C:\Packages\example.alcomdextension --enable
alcomd extension update dev.example.tools C:\Packages\tools.alcomdextension --data-choice reuse
alcomd extension install --url https://example.org/index.json --version 1.0.0
```

`extension update ID` 同样接受 `--url URL --version VERSION`。可选 `--expected-source-fingerprint` 限定来源，更新可选 `--expected-revision` 限定当前修订。未指定时 Core 自行读取。默认安装后停用，更新保留启用状态。资料选择使用 `--data-choice reuse` 或 `--data-choice fresh`。两条命令均可省略 `--idempotency-key`，需要跨进程重试时应主动传入稳定键。

只有希望先检查包内容并锁定版本时才需要以下预演与提交命令。

预演结果包含 `plan`。调用者保存 `plan.planId`，同一主体可立即提交。

更新预演会并列显示现有版本与候选版本的作者、来源、运行模式和包摘要，列出有变化的页面、CLI 命令、MCP 工具、仓库与模板。机器输出通过 `plan.updateReview` 提供原版本信息和变更列表。

1. `extension plan-install PACKAGE` 或 `extension plan-install-from-source URL VERSION --expected-source-fingerprint DIGEST` 生成计划。默认停用，`--enable` 表示安装并启用。用 `extension inspect-source URL` 取得版本和来源指纹。
2. 更新时可先执行 `extension check-update ID`。用 `extension plan-update ID --expected-revision N` 指定当前修订，再选 `--package-path PACKAGE` 或 `--url URL --version VERSION --expected-source-fingerprint DIGEST`。更换来源时用 `--data-choice reuse` 继续使用原资料，或用 `--data-choice fresh` 保留旧资料并新建目录。更新保留启用意图。
3. 使用返回的 `planId` 和自选幂等键执行 `extension apply-install PLAN --idempotency-key KEY` 或 `extension apply-update PLAN --idempotency-key KEY`。原调用方可直接提交，不需要审批。
4. 回复丢失时按原参数和原键取回任务。

`extension enable ID` 和 `extension disable ID` 使用 `--expected-revision N --idempotency-key KEY`。启用时加 `--recover` 请求重试已隔离的后端。卸载用 `extension plan-uninstall ID --expected-revision N`，默认保留资料，显式加 `--data-disposition delete-data` 才删除。用 `extension apply-uninstall PLAN --idempotency-key KEY --yes` 确认原预演。

项目复制、目录删除和 Unity 迁移使用 `--plan-idempotency-key` 创建计划。直接确认执行时另传 `--idempotency-key`，预演可省略执行键。回执未知时携原参数与原键重试。
# Core desktop actions

`desktop focus-project-unity <PROJECT_ID> --expected-revision <REVISION> --idempotency-key <KEY>` requests activation of the project's running Unity editor on the Core machine. `outcome: "requested"` means Core issued the activation attempt. The operating system decides whether the window moves to the front. `desktop open-project-directory <PROJECT_ID> --idempotency-key <KEY>` opens the registered directory. `desktop open-unity-hub-download --idempotency-key <KEY>` opens the official Unity download page. Reuse the original key and arguments to recover a lost response. All three commands reject `--dry-run`.


## 扩展声明的 CLI 命令

`extension commands [--extension-id ID] [--cursor CURSOR] [--limit LIMIT]` 列出已启用扩展的命令和参数结构。`extension run EXTENSION_ID COMMAND [--arguments JSON] [--idempotency-key KEY] [--catalog-fingerprint DIGEST]` 由 Core 向同一受管原生进程分派，默认输入为空对象。幂等键单独传入。自动化调用应保存此键。传入的目录指纹取自按相同 ID 查询的 `extension commands --extension-id ID`。省略时 CLI 在分派前读取当前目录指纹。发现目录变化时须重新查看命令。

命令不提供通用 `--dry-run`。返回的 `executionId` 可用于查询关联记录，`operationIds` 列出 Core 已受理的任务。即使扩展中断也应核查这些任务，用原命令、原参数和原键恢复回执。同键异参冲突。日志示例为 `logs read --filter '{"relatedExecutionId":"22222222-2222-4222-8222-222222222222"}'`。

扩展停用、隔离、更新或卸载后，原主体仍可按原参数和原键找回回执。已受理调用可携带原目录指纹。恢复不启动扩展。新调用必须通过当前目录、实例和参数校验，已经撤下的命令无法接受新请求。


`settings update`、`unity hub-open` 和 `repository export-list-file` 要求 `--idempotency-key`。同一次操作的回执丢失时，发送原参数和原键。Hub 使用 `--expected-revision` 及设置中观察到的 `--expected-target-token`，目标为 null 时省略 token。仓库导出写入 `.alcomdrepositories`，需要目标文件路径和 `--expected-fingerprint`。交互模式中确认导出，自动化调用显式提供 `--yes`。

## 导入仓库清单

1. `repository inspect-list-import <PATH>` 解析 Core 所在机器上的原生配置文件或 VCC TXT，返回文件指纹和逐行结果。
2. `repository preview-list-import <PATH> --expected-fingerprint <FINGERPRINT> --idempotency-key <KEY>` 下载并解析仓库，返回 `previewId`、仓库名称、软件包摘要及逐行结果。用 `--overwrite-existing=false` 保留已有配置。重试失败项时提供 `--previous-preview-id <ID>`，并为新的准备请求指定新键。准备回包丢失后重发原请求。查看后续包列表用 `repository list-import-packages <PREVIEW_ID> --line <LINE> --offset <OFFSET>`。
3. `repository apply-list-import <PREVIEW_ID> --idempotency-key <KEY>` 提交已审阅的添加和更新项。交互模式下核对预览 ID 并确认，自动化调用显式提供 `--yes`。回执丢失时重用原预览 ID 和提交键。

`repository cancel-list-import --idempotency-key <KEY>` 用准备或登记阶段各自的键停止接纳新条目。

## 客户端入口

`alcomd import preview --source vcc --source-root <绝对路径> --category projects --json` 返回预览。确认后执行 `alcomd import apply --source vcc --source-root <绝对路径> --category projects --plan-digest <摘要> --yes`。见[类别表](../../migrations/v3/README.md)。

`alcomd mcp stdio` 的标准输出仅传输协议消息。`alcomd mcp serve`、`alcomd mcp serve-https` 和 `alcomd mcp connect` 见[回环合同](../mcp/http-loopback-v1.md)。

## 产品更新

先用 `alcomd product-update status` 查看本次安装的更新途径。MSI 返回 `windowsInstaller`，可按下方步骤检查、下载并打开 Windows Installer。安装向导会保留原目录和安装范围。只有用户确认更新后才请求关闭相关程序。`installerOpen` 只表示安装器已打开。

`debianPackage` 可按下方步骤更新。安装时需在桌面会话中授权 APT 升级。`microsoftStore`、`macosBundle` 分别由 Microsoft Store 和 Sparkle 维护。人类可读输出会说明操作方法，JSON 和 NDJSON 保留 Core 的状态结构。收到后两种状态或 `unsupported` 后无需继续轮询。

运行 `alcomd product-update check`，通过 `alcomd product-update status --json` 查询共享状态。对 `available` 中的版本执行 `alcomd product-update download --version <版本>`。检查或下载期间可用 `alcomd product-update cancel` 取消。到达 `ready` 后，使用 `alcomd product-update install --version <版本>` 确认交接，非交互模式要求显式 `--yes`。收到 `installing` 后继续查询，AppImage 和 DEB 交接需要其他客户端退出。参见[更新合同](../rpc/alcomd-rpc-v1.md#产品更新)。
