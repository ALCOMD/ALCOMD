# `.alcomdextension` v1 内容校验

## 扩展身份、包内容与安装来源

- ExtensionId 是扩展唯一身份。相同 ID 表示同一个扩展，第二次安装遇到已有安装记录时返回冲突。
- 包内容使用 `alcomd-extension-content-sha256-v1` 摘要。相同 ID、相同版本的已记录包内容发生冲突时拒绝覆盖。
- 用户可以选择本地包或单扩展源中的版本。第一方身份由 Core 根据受控发行来源确定。所有扩展使用同一包格式、Host、权限、范围、撤销语义与运行配额。

## 内容摘要

所有普通文件先通过 [ZIP 包配置](package-profile-v1.json) 的路径、大小与条目检查，再按规范化 UTF-8 路径的字节顺序升序排列：

```text
ASCII "ALCOMD-EXT-CONTENT-SHA256-V1\0"
for each regular file:
    u32-le(path UTF-8 byte length)
    path UTF-8 bytes
    u64-le(uncompressed content byte length)
    exact uncompressed content bytes
```

路径使用 NFC Unicode 和 `/`，大小写及等价 Unicode 冲突在摘要前拒绝。空文件计入摘要。目录、条目顺序、时间戳、压缩方式和其他 ZIP 容器元数据不改变内容摘要。根目录的 `package.json` 按原始字节计入内容摘要，其键顺序或空白变化会改变摘要。Core 分别计算清单和组件原始字节的 SHA-256。

## 安装计划与数据归属

计划冻结 ExtensionId、版本、实际来源、包内容和组件摘要、权限及安装条款。Apply 复核同一计划及其包内容，拒绝被换包或过期的请求。

在线安装先校验 [扩展源索引](source-v1.md) 中该版本的 ZIP SHA-256，再检查包格式、内容、ID、版本和 API。用户同意冻结的条款及必需权限后，安装与初始授权同事务提交。可选权限按当前授权流程管理。

卸载时选择保留的数据绑定 ExtensionId。重装同 ID 的扩展时接入该数据。重新安装使用新的权限确认，作用域、运行租约和能力仍由 Core 管理。
