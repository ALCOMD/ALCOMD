# ALCOMD 扩展清单 v1

扩展包以根目录的 `package.json` 声明身份和内容。Core 在预览时读取数据，不启动扩展。一个包可以只提供资源，可以只提供原生程序，也可以同时提供两者。启用后，原生程序以当前操作系统账号运行，能直接使用该账号可访问的文件、网络及本地服务。作者应在说明中写清程序会做什么。

[清单结构](manifest-v1.schema.json) · [包内容与摘要](package-content-v1.md) · [资源目录](resources-v1.schema.json) · [在线源](source-v1.md)

## 清单示例

下面的纯资源扩展为项目添加一个仓库。包内只有两份 JSON 文件。

`package.json`

```json
{
    "schema": 1,
    "api": 1,
    "id": "dev.example.repositories",
    "version": "1.0.0",
    "displayName": "Project repositories",
    "author": {"name": "Example Studio", "email": "author@example.org"},
    "license": "MIT",
    "resources": {"catalog": "resources/catalog.json"}
}
```

`resources/catalog.json`

```json
{
    "repositories": [{"key": "official", "url": "https://vrchat.github.io/packages/index.json"}],
    "templates": []
}
```

需要解析本地文件、提供交互页面或注册命令时，可按下一份清单提供原生程序。示例包必须包含清单中列出的全部文件。作者可按实际支持范围省略平台或入口。

```json
{
    "schema": 1,
    "api": 1,
    "id": "dev.example.inspector",
    "version": "1.0.0",
    "displayName": "Package inspector",
    "author": {"name": "Example Studio", "email": "author@example.org"},
    "license": "MIT",
    "backend": {
        "mode": "on_demand",
        "targets": {
            "windows-x86_64": "bin/windows-x86_64/inspect.exe",
            "linux-x86_64": "bin/linux-x86_64/inspect",
            "macos-aarch64": "bin/macos-aarch64/inspect"
        }
    },
    "ui": {"pages": "ui/pages.json"},
    "cli": {"commands": "cli/commands.json"},
    "mcp": {"tools": "mcp/tools.json"}
}
```

## 身份与版本

- 清单为 UTF-8 JSON 对象，最多 128 KiB，无 BOM、重复键或未知字段。可选字段省略时使用默认行为。清单中的 `null` 不代表省略。
- `schema` 和 `api` 均为整数 1。`id` 为扩展的唯一身份，长 3 到 255 个字符，至少两段，用点分隔。每段使用小写 ASCII 字母、数字及内部连字符。
- `version` 为最长 128 字节的严格 SemVer。数字核心各项不超过无符号 64 位整数范围。相同 ID 和版本的已登记内容及 ZIP 摘要不可变。
- `author.name` 遵循显示名称规则，`author.email` 为非空文本。可选的 `author.url` 和 `licensesUrl` 为无账号凭据的绝对 HTTP 或 HTTPS 网址。可选的 `keywords` 为文本数组。
- 提供 `license` 或根目录的普通文件 `LICENSE.md`，也允许同时提供。仅 `licensesUrl` 不满足要求。电子邮箱、关键词和许可文本均须包含非空白字符，禁止控制字符。

## 展示文案


`displayName` 是扩展的必填显示名称。名称必须非空，最多 120 个 Unicode 字符，禁止控制字符。可选 `description` 必须非空，最多 2,048 个 UTF-8 字节，禁止 NUL。可选对象 `localizations` 按包含语言和地区的 BCP 47 标签记录展示文案。键不区分大小写且必须唯一。每个语言项包含 `displayName`、`description` 中的至少一个字段，各字段与原文应用相同的校验。语言标签指目标界面的语言，文案本身可保留原文。

客户端逐字段应用 [在线源展示文案规则](source-v1.md#展示文案)。扩展身份由 `id` 确定。

## 安装条款

`installation_terms` 可省略。提供时，只含 `title` 和 `text`，两者都要包含非空白字符。标题最多 128 个 Unicode 字符，禁止控制字符。正文最多 16,384 个 UTF-8 字节，允许换行、回车和制表符。条款在安装和更新预览中展示。任何清单内容变动都会改变内容摘要。

## 声明固有资源

`resources.catalog` 固定为 `resources/catalog.json`。目录不超过 64 KiB，同时包含 `repositories` 和 `templates` 两个数组。每组最多 256 条，组内 `key` 唯一，满足 `^[a-z][a-z0-9-]{0,63}$`。纯资源包至少包含一项有效资源。

- 仓库使用 `key`、`url`。地址为无凭据、无片段的 HTTPS URL，输入最多 2,048 个 UTF-8 字节。
- 模板使用 `key`、`archive`，引用包内的 `resources/templates/<文件标识>.alcomdtemplate`。文件标识遵循与资源键相同的字符规则。每份模板必须通过项目模板导入校验。

启用时由 Core 按声明顺序登记。停用或卸载撤下该扩展的登记，保留用户自己添加的内容。更新按资源键比较内容，未变化的登记保留身份和位置。变更或新增的资源按声明顺序追加。

## 原生程序与入口

`backend.mode` 指定初始运行条件。可选 `on_demand`、`follow_core`、`follow_gui`、`follow_cli`、`follow_mcp`。扩展可通过 `lifecycle.setMode` 保存新条件，详见[生命周期](lifecycle-v1.md)。`backend.targets` 至少声明一个支持平台，平台与程序路径的对应关系见上例。每个程序必须位于 `bin/<平台>/` 内，依赖文件放在同一平台目录。Windows 程序名必须以 `.exe` 结尾。Core 根据本机系统和 CPU 架构选择程序，缺少目标时拒绝安装。

`ui`、`cli`、`mcp` 均可独立省略。提供其中任一项都需要 `backend`。清单只能引用上例所列的固定文件，未声明的入口文件不能随包分发。每份入口目录是最多 64 KiB 的 JSON 对象，包含整数 `version` 1 和 1 到 32 条声明。每组内名称唯一，名称必须匹配 `^[a-z][a-z0-9_]{0,31}$`。

| 目录 | 数组 | 声明 |
| --- | --- | --- |
| `ui/pages.json` | `pages` | 每页有 `id`、`title` 和 1 到 64 个不重复的 `components` 名称。各 GUI 在自己的窗口内按节点协议渲染。 |
| `cli/commands.json` | `commands` | 每项包含 `name`、`title`、`description`、`inputSchema`、`outputSchema`，可用 `handler` 共享实现。 |
| `mcp/tools.json` | `tools` | 字段与命令相同。Core 将扩展身份和局部名称映射为 MCP 工具名。 |

输入和输出的根类型均为 `object`，不得在输入属性中占用 `idempotency_key`。不允许重复 JSON 键，包括嵌套的 Schema 和平台映射。入口随启用登记，停用或卸载即撤下。
