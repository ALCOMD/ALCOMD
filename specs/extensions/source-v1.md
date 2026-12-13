# 单扩展在线源 v1

一个匿名 HTTPS 索引只发布一个扩展的版本列表。扩展目录站点可展示多个扩展，每个安装链接指向对应的独立索引。索引、安装页和包清单是三种不同的数据。[索引结构](source-v1.schema.json)与[扩展包清单](manifest-v1.md)共同确定候选身份。

## 索引

```json
{
    "format": "alcomd-extension-source-v1",
    "packages": {
        "dev.example.inspector": {
            "versions": {
                "1.0.0": {
                    "displayName": "Package inspector",
                    "localizations": {"zh-CN": {"displayName": "包检查器"}},
                    "apiMajor": 1,
                    "url": "https://example.invalid/inspector-1.0.0.alcomdextension",
                    "zipSHA256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            }
        }
    }
}
```

索引为最多 1 MiB 的 UTF-8 JSON 对象。拒绝重复键、未知字段和无效的 ID、版本、摘要或 URL。`packages` 中恰有一个合法扩展 ID。`versions` 有 1 到 256 项，键为最长 128 字节的严格 SemVer。每项包含显示名称、API 主版本、下载地址和小写 64 位十六进制 ZIP SHA-256。简介和本地化文案可省略。Core 按版本降序返回，允许展示其他正整数 API 主版本，当前只能安装 API 1。

## 展示文案

发布工具从每个已验证包读取该版本的 `displayName`、`description` 和 `localizations`，字段遵循[清单展示规则](manifest-v1.md#展示文案)。客户端逐字段选择。

1. 忽略大小写精确匹配界面的完整语言标签。
2. 如无对应字段，查找仅地区不同、其余子标签完全一致且提供了该字段的候选。完整标签转小写后按 ASCII 升序取第一个。
3. 使用此版本的原文。未写原文简介时省略对应字段。

检查安装计划时以实际下载并通过校验的包清单为准，索引中的展示名称不证明作者身份。

## 安装与更新

| 方法 | Core 行为 |
| --- | --- |
| `extensions.install`、`extensions.update` | 直接提供索引地址、版本和幂等键，更新另传扩展 ID。未指定来源指纹时由 Core 读取并固定，调用方无需预先查询或生成计划。 |
| `extensions.inspectSource` | 根据 `url` 读取索引，返回规范化来源、扩展 ID、版本列表及 `sourceFingerprint`。不下载或运行程序。 |
| `extensions.planInstallFromSource` | 接收 `url`、`version` 和 `expectedSourceFingerprint`，可指定 `enable`、`dataChoice`。重新读取索引，指纹变化时在下载前拒绝。 |
| `extensions.checkUpdate` | 手动查询已登记在线来源的可用版本。该查询不应用更新。 |
| `extensions.planUpdate` | 指定扩展 ID、当前修订和新的候选来源，按更新时的状态保留启用意图。 |
| `extensions.applyInstall`、`extensions.applyUpdate` | 使用可选预览的计划 ID 及幂等键提交，受理后通过任务回执查询结果。 |

Core 下载前核对所选版本的 API，下载后校验 ZIP SHA-256、[包内容](package-content-v1.md)、本机目标、ID 和版本。索引指纹通过 SHA-256 绑定域标识 `ALCOMD-EXT-SOURCE-V1\0`、规范化的索引请求地址、零字节和经校验的确定性索引序列化结果。JSON 空白或对象键顺序不改变指纹。URL 查询顺序变化会改变指纹。

计划进一步绑定来源指纹、版本、下载地址、ZIP 与内容摘要、条款及所选操作。内容变化后须重新生成计划。默认安装为停用。首次引导的 VRChat 用途步骤仅可自动启用受核实的官方稳定纯资源包，包不得带条款、后端或可执行入口。普通在线源和本地文件均支持直接安装。

## 传输与发布

索引和文件 URL 均使用 HTTPS，不能带凭据或片段，原始及规范化地址最长 8,192 字节。保留查询顺序。最多跟随十次 HTTPS 重定向。下载端使用匿名请求，禁止发送 Referer。索引排队和请求超时各 30 秒，文件请求超时 600 秒，连接超时 10 秒。归档大小上限为 1 GiB。缓存按 ZIP 摘要识别，旧字节不满足新摘要。测试证书仅限隔离测试构造，生产环境使用正常信任链。

发布工具核对 `.alcomdextension`、与根清单字节一致的 `.package.json` 和同时覆盖两件附件的 `SHA256SUMS.txt`。索引中同一版本只允许一个下载地址和一份摘要。公开索引与安装页只能在附件核对完成后同步更新。[同版替换演练](../../docs/testing/native-extension-reissue.md)单独固定两款候选，不能用来覆盖其他版本或绕过已登记内容冲突。
