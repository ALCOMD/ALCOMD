# 扩展包与内容校验 v1

文件后缀为 `.alcomdextension`，容器为单卷 ZIP。作者先依照[清单](manifest-v1.md)准备文件，再按[包配置](package-profile-v1.json)打包。解包前校验布局和配额。安装目录中的文件在启用前仍需通过相同的声明与摘要校验。

## 文件布局

| 路径 | 用途 |
| --- | --- |
| `package.json` | 必需的根清单。 |
| `LICENSE.md` | 可选许可文件。清单未写 `license` 时必需。 |
| `resources/catalog.json`、`resources/templates/*.alcomdtemplate` | 已声明的仓库、模板目录和模板文件。 |
| `bin/<目标>/` | 该目标的程序及本地依赖。只允许声明过的目标。 |
| `ui/pages.json`、`cli/commands.json`、`mcp/tools.json` | 可独立选择的静态入口声明。 |

纯资源包不包含程序或交互入口。所有普通文件都必须属于上述布局。程序文件本身不会在预览、下载或校验过程中执行。Unix 上成功解包后为选中的程序设置当前用户可执行模式。

## 路径与配额

使用 UTF-8 相对路径和正斜杠，按段规范化为 NFC。最多 16 段，规范化后最多 512 字节。禁止空段、点段、父目录、反斜杠、冒号、ASCII 控制字符、结尾的点与空格、Windows 保留设备名。拒绝重复、Unicode 规范化或大小写冲突以及文件与目录互相遮蔽。

仅接收存储和 Deflate 压缩。拒绝加密、多卷、ZIP64、目录末记录尾随数据、链接、重解析点和特殊文件。归档最大 1 GiB，最多 1,024 个条目，单文件解压后最大 1 GiB，解压总量最大 4 GiB，单条目膨胀倍数不超过 1,000。清单最多 128 KiB，每份入口及资源目录最多 64 KiB。

## 内容摘要

普通文件按规范化路径的 UTF-8 字节升序排列。按以下格式逐项输入 SHA-256 生成 `alcomd-extension-content-sha256-v1` 摘要。

```text
ASCII "ALCOMD-EXT-CONTENT-SHA256-V1\0"
for each regular file:
    u32-le(path UTF-8 byte length)
    path UTF-8 bytes
    u64-le(uncompressed content byte length)
    exact uncompressed content bytes
```

空文件计入摘要。目录条目、条目顺序、时间戳、压缩方式等容器元数据不影响内容摘要。根清单按原始字节计入，键顺序和空白变化都会改变内容摘要。Core 还单独计算原始 ZIP 和原始根清单的 SHA-256。重新压缩后，即使内容相同，原始 ZIP 摘要也可能改变。

## 安装计划与资料归属

计划冻结扩展身份、目标版本、来源证据、包摘要、条款、启用意图和资料选择。更新同时绑定原修订、原包摘要和原启用状态。单次决定有效期 15 分钟，只能消费一次。受理后以原幂等键和相同请求取得原回执。替换文件、来源或选项都需重新准备。

版本登记保留原始 ZIP 与内容摘要。对已安装、卸载留痕或正在提交的同一 ID 和版本，任一摘要冲突都拒绝覆盖。[两款 0.1.0 的隔离演练](../../docs/testing/native-extension-reissue.md)仅校对候选发布资料，没有放宽生产规则。

资料目录独立于版本目录。卸载可保留或删除资料。仅经核实的同一在线源可自动接续保留资料。换源或来源不确定时由用户选择继续使用、另建资料并保留原件，或取消操作。
