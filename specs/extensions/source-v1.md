# 单扩展源在线安装 v1

状态：M8 已批准合同，本地实现与定向验证中。与 VPM 相似的单扩展版本索引，不解析 VPM 清单，不提供升级或扩展市场。

同一匿名 HTTPS URL 返回 UTF-8 JSON，`format` 为 `alcomd-extension-source-v1`，`packages` 恰好一个合法 ExtensionId。该扩展项包含 `versions`，版本键为严格 SemVer，最多 256 项。版本记录包含 `displayName`、可选 `description` 和 `localizations`、`apiMajor`、绝对 HTTPS `url` 与小写 64 位 `zipSHA256`。Schema 见 [source-v1.schema.json](source-v1.schema.json)。重复 JSON 键、未知字段和无效身份、版本或 URL 均拒绝，实际索引读取上限 1 MiB。不同 API 的版本可见，当前只能准备 API 1。Core 按 SemVer 降序返回，GUI 默认最高受支持正式版，只有预发布时由用户选择。

```json
{"format":"alcomd-extension-source-v1","packages":{"dev.example.extension":{"versions":{"1.0.0":{"displayName":"Example","description":"Example extension.","localizations":{"zh-CN":{"description":"示例扩展。"}},"apiMajor":1,"url":"https://example.invalid/extension-1.0.0.alcomdextension","zipSHA256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}}}}
```

## 展示文案

发布模板从每个经过验证的包内 Manifest 读取该版本的展示文案。字段与 [包清单展示规则](manifest-v1.md#展示文案) 共用名称和校验规则。客户端按当前选中版本逐个字段显示，切换版本时使用新选择的版本记录。按以下顺序选取单个字段：

1. 不区分大小写精确匹配完整语言标签。
2. 查找语言标签仅地区不同且提供了该字段的候选。其余子标签（包括文字系统）必须一致。将完整标签转为小写后按 ASCII 顺序排序，取第一个候选。
3. 使用该版本的字段原文。未写原文简介时省略显示。

| RPC / capability | 行为 |
| --- | --- |
| `extensions.inspectSource({url})` | 认证客户端和 `extensions.manage`；仅读取清单，返回 URL、扩展 ID、各版本的 API 和展示文案，以及 `sourceFingerprint`。无下载包、安装或授权。 |
| `extensions.planInstallFromSource({url,version,expectedSourceFingerprint})` | 同上；重新读取完整索引，先比较指纹，变化即既有revision_conflict，尚未下载。下载所选版本，复验 ZIP 摘要、包格式和内容树，再核对根目录 `package.json` 声明的 API、ID 和版本，生成不可变安装计划。 |
| `extensions.remote-install.v1` | 两个新RPC的协商能力；不改现有WIT、权限名或扩展联网能力。 |

URL仅HTTPS，无userinfo/fragment；合法查询参数及顺序保持。最多10次HTTPS重定向，拒绝降级及带userinfo/fragment目标。请求匿名，不读取凭据存储，不发送认证头或Referer，沿用现有代理和全局下载并发/原子缓存。索引排队/请求各30秒；文件请求600秒、连接10秒，文件实际读取最多64MiB。失败和日志不带原始响应、认证信息或敏感URL查询。`extension_source_invalid` 表示格式/身份不匹配，`extension_source_unavailable` 表示连接/状态/TLS等失败，摘要及大小复用package_integrity_mismatch/package_download_too_large。包结构或 Manifest 错误使用扩展安装的现行错误。

sourceFingerprint以域分隔SHA256绑定规范化请求URL及已校验、排序后的完整索引；JSON空白或对象顺序不改变指纹，地址查询顺序变化会改变。PlanFingerprint额外绑定包内容树和来源证据。State1 的安装计划使用 remote_source_json 冻结来源；保存清单URL、版本、索引指纹、下载URL和ZIP摘要，其余列/数据/外键和不可变触发条件保留。Apply前复核缓存ZIP与冻结摘要，继续校验包内容和扩展身份、Operation、幂等及恢复。安装详情只展示来源URL/版本，不暴露缓存路径。已安装冲突不替换现有包。

GUI工具栏“安装扩展”主按钮直接打开网址输入，右侧下箭头菜单提供“本地文件”；弹窗不再放来源分段。在线网址输入阶段底部仅有“取消／继续”，Core获取扩展信息后由用户选择版本，主操作变为“安装扩展”→包内条款和必需权限两步确认（空步骤跳过）→原Apply/Operation。网址框Enter触发当前步骤，保留IME输入。拒绝不Apply，不授予权限；最终同意仅授予必需能力。准备阶段可关闭或Esc取消，含关闭动画期间阻断迟到结果；Core仍可能完成缓存或留下未应用Plan，取消不意味着回滚，也不会自动Apply。Apply接受后的任务沿用原规则，不因关闭连接取消；结果未知仍不盲目重试。

测试CA仅通过test-kill-gates私有构造器注入，正式入口始终使用正常受信任根，不写系统信任或关闭TLS验证。
