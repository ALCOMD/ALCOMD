# ALCOMD Extension Manifest v1

状态：v1 JSON 清单合同已批准并实施。

`.alcomdextension` 归档在根目录包含一份 `package.json`。文件是无 BOM 的 UTF-8 JSON，最外层为对象。
所有层级的对象键必须唯一。属性按 [Manifest JSON Schema](manifest-v1.schema.json) 校验，未知字段拒绝。
文件名和 JSON 格式沿用 VPM 的包清单惯例。 [VPM 包格式](https://vcc.docs.vrchat.com/vpm/packages/)

## 清单示例

```json
{
    "schema": 1,
    "id": "dev.example.project-summary",
    "displayName": "Project Summary",
    "description": "Summarize the active Unity project.",
    "localizations": {
        "zh-CN": {
            "description": "汇总当前 Unity 项目。"
        }
    },
    "version": "1.0.0",
    "api": 1,
    "author": {"name": "Example Publisher", "email": "author@example.test"},
    "license": "MIT",
    "entrypoints": {
        "component": "component/extension.wasm"
    },
    "ui": {
        "protocol": "portable-v1"
    },
    "interfaces": {
        "required": [
            "alcomd:extension/host-data@1.0.0",
            "alcomd:extension/host-projects@1.0.0"
        ],
        "optional": []
    },
    "permissions": {
        "required": ["projects.read"],
        "optional": ["background.run"]
    }
}
```

`author` 提供作者信息。`name` 必填，采用与 `displayName` 相同的文本规则。`url` 可选。`email` 按 VPM 规则必填。`license` 提供非空白许可证文本，禁止控制字符。包根包含普通文件 `LICENSE.md` 时可以省略 `license`。Core 在归档检查和安装目录复核时验证这个条件。`LICENSE.md` 按普通文件规则计入包内容摘要。`licensesUrl` 可选。两个网址均为无凭据的绝对 HTTP(S) URL。`keywords` 为可选字符串数组，省略等同空数组。邮箱和每个关键词均须为非空白且无控制字符的文本。ExtensionId 是唯一扩展身份。第一方来源与授权由 Core 根据实际来源和用户授权确定。

## 展示文案

`displayName` 是扩展的必填显示名称。名称必须非空，最多 120 个 Unicode 字符，禁止控制字符。可选 `description` 必须非空，最多 2,048 个 UTF-8 字节，禁止 NUL。可选对象 `localizations` 按包含语言和地区的 BCP 47 标签记录展示文案。键不区分大小写且必须唯一。每个语言项包含 `displayName`、`description` 中的至少一个字段，各字段与原文应用相同的校验。语言标签指目标界面的语言，文案本身可保留原文。

客户端逐字段应用 [在线源展示文案规则](source-v1.md#展示文案)。扩展身份由 `id` 确定。

## Identity 与版本

- `id` 是 3-255 ASCII bytes 的 lowercase reverse-DNS，segment 以字母或数字开始和结束，可含内部 `-`。
- `version` 是不含前导 `v` 的完整 SemVer，最多 128 bytes；build metadata 是 package identity 的一部分。
- `api = 1` 表示 Extension ABI major 1。Manifest 不能用范围隐式接受另一 major。
- required/optional interface 使用完整 versioned WIT interface ID，最多各 32 项。required 不可满足时不能 enable；
  unknown optional interface 可忽略。
- 包内容按 [内容摘要合同](package-content-v1.md) 计算 SHA-256。

## Background integration targets

The background integration world is requested by declaring `alcomd:extension/guest-background@1.0.0`, `alcomd:extension/host-local-ipc@1.0.0`, and `alcomd:extension/host-unity-sessions@1.0.0` in `interfaces.required`. Partial declarations and optional declarations of these three interfaces are rejected.

`local_ipc_targets` is a table of up to eight named targets. A manifest with targets declares `local-ipc.connect` as optional and lists `background.run`, `projects.read`, and `unity.sessions.read` as required or optional. Every target supplies a `label` and at least one platform section. Names are sorted, unique literal basenames.

| Platform section | Fields |
| --- | --- |
| `windows` | `pipe_names`, `executable_name`, and the exact Authenticode signer organization in `publisher` |
| `macos` | `socket_names`, `bundle_identifier`, and `team_identifier` from the Apple signing identity |
| `linux` | `socket_names` and the canonical absolute `system_executable` installed in a root-owned non-user-writable directory tree |

The scope key is lowercase SHA-256 over `alcomd-local-ipc-target-v1`, target ID and label, followed by the present platform sections in Windows, macOS, Linux order. Each section contributes its lowercase name, the identity values in table order, the endpoint names in sorted order, and one empty terminator. Every field is encoded as UTF-8 with a trailing NUL. Declared values contain no NUL. Target declarations are informational until an explicit grant is committed.

## Entrypoint 与 UI

- `component` 必须精确为 `component/extension.wasm`。`background_component` 与 `ui_entry` 是未知字段并 fail closed；
  不存在 alias、deprecated parser 或 compatibility warning。
- `ui` 可选，纯后端扩展可以省略。声明时只包含值为 `"portable-v1"` 的 `protocol`，表示唯一隐式 main Portable UI，
  且要求导出 `alcomd:extension/guest-ui@1.0.0`。每个组件都要求生命周期导出。
- native DLL、`.so`、`.dylib`、script/shell entrypoint 和 static Web UI asset 均禁止。
- entrypoint 经过 `package-profile-v1.json` 的 normalized path、type、digest 和 quota 检查。

## 权限

- Manifest 只声明 permission name，不包含 scope 或 grant。scope 由 daemon grant authority 保存。
- 全部当前可授权扩展权限均可放入required或optional，二者互斥。required未授予时不能enable/打开UI；optional未授予时对应Host调用拒绝，不自动授权。
- 声明用于说明安装需求，不再是用户显式授权的上限；未声明但可授权的权限也可在管理页开启。接口、工具声明及调用者自身权限仍独立验证。
- UI-only extension 可由交互 UI 会话按需启动，`background.run` 按权限流程授予。
  Project read grant 使用 `Global/*`，覆盖当前及以后登记项目的安全摘要，不逐ProjectId授权；
  它不允许 guest 读取项目路径、项目文件或 `state.db`。
- `network.request`、filesystem、clipboard、notification、Discord 与 private GUI authority 不属于本合同。

## 长度与确定性

- `package.json` 按 [ZIP 包规范](package-profile-v1.json) 的普通文件规则校验。归档、单文件、解压总量和条目解压倍率采用 ALCOMD 的 VPM 兜底限额。展示文案遵循各字段规则，其他字符串禁止 NUL 和控制字符。数组顺序不影响授权优先级。
- required/optional permission 各最多 64 项、去重且 lexicographic canonical order。
- required/optional interface 各最多 32 项、去重且 lexicographic canonical order。
- 同一 ExtensionId 和 version 的已记录包内容发生冲突时不得静默覆盖。

## 安装条款与明确同意

可选对象 `installation_terms` 包含 `title` 和 `text`。标题非空，最多 128 个 Unicode 字符，禁止控制字符。正文非空，UTF-8 最多 16,384 字节，只允许换行、回车和制表控制字符。Core 从包内 Manifest 读取，界面以纯文本展示。省略该对象时跳过条款步骤。

Plan冻结条款与权限声明。GUI先确认作者条款，再集中确认required权限；最后一次确认才调用带consent的applyInstall。拒绝不提交，不产生安装/授权Operation。Core以相同Plan fingerprint验证同意；安装登记与初始required grants同事务提交；optional/未声明默认关闭。条款同意不构成包安全认证，不替代包内容校验、沙箱及双 Principal 检查。用户发起的安装完成后仍为 `installed_disabled`。随包入口仅接受没有安装条款和必需权限的已验证包。 CLI 命令和 MCP 工具在启用后按各自声明发现。


## 声明固有资源

可选字段 `resources.catalog` 的值为 `"component/resources.json"`，指向扩展包内的封闭 JSON 对象。 [资源声明 Schema](resources-v1.schema.json)
`repositories` 数组元素有 `key`、`url`，`templates` 数组元素有 `key`、`archive`。
同一数组的键唯一，可使用以小写 ASCII 字母开头、至多 64 个小写 ASCII 字母、数字或连字符的键。仓库使用匿名 HTTPS。模板归档位于 `component/templates/`，文件名由资源键样式与 `.alcomdtemplate` 后缀组成。

安装校验包结构与内容。启用时 Core 发布资源，禁用、隔离或进入卸载时撤下该扩展的贡献。

## 声明命令和工具

必填字段 `entrypoints.component` 指向包内后端。可选字段 `ui.protocol`、`cli.commands` 和 `mcp.tools` 分别声明三个入口，受 Schema 约束的值依次为 `"portable-v1"`、`"component/cli-commands.json"` 和 `"component/mcp-tools.json"`。启用后即可发现已声明的入口。Core 在调用时核实声明中的业务操作、调用者与扩展权限。CLI 的局部命令名由完整扩展 ID 隔离。 [命令声明](cli-commands-v1.schema.json) · [工具声明](mcp-tools-provider-v1.schema.json)
