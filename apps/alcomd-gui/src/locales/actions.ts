import type { TranslationTable } from "../i18n-types";

// Existing terms follow the frozen v3 resources; v4-only text is authored for this GUI.
export const actionMessages: TranslationTable = {
    "VRChat SDK": { "zh-CN": "VRChat SDK", "ja-JP": "VRChat SDK" },
    "Migration target": {"zh-CN": "迁移位置", "ja-JP": "移行先"},
    "Migrate a copy": {"zh-CN": "迁移副本", "ja-JP": "コピーを移行"},
    "Upgrade in place": {"zh-CN": "原地升级", "ja-JP": "元のプロジェクトを更新"},
    "Copy folder name": {"zh-CN": "副本目录名", "ja-JP": "コピー先のフォルダー名"},
    "Back up this project before upgrading in place.": {"zh-CN": "原地升级前请先备份此工程。", "ja-JP": "元のプロジェクトを更新する前にバックアップしてください。"},
    "After uploading this avatar or world with Unity 6, you can no longer update it with Unity 2022.": {"zh-CN": "用 Unity 6 上传此 Avatar 或 World 后，就无法再用 Unity 2022 更新该内容。", "ja-JP": "Unity 6 でこのアバターまたはワールドをアップロードすると、Unity 2022 では同じコンテンツを更新できなくなります。"},
    "Complete the VRChat SDK Upgrade Wizard in Unity.": {"zh-CN": "请在 Unity 中完成 VRChat SDK 升级向导。", "ja-JP": "Unity で VRChat SDK のアップグレードウィザードを完了してください。"},
    "Enable Show prerelease packages in package settings, then try again.": {"zh-CN": "请在软件包设置中开启「显示预发布包」后重试。", "ja-JP": "パッケージ設定でプレリリース版の表示を有効にしてから、もう一度お試しください。"},
    "Open project details": {"zh-CN": "打开项目详情", "ja-JP": "プロジェクトの詳細を開く"},
    "Relative to default project directory": { "zh-CN": "相对于默认项目目录", "ja-JP": "既定のプロジェクトディレクトリからの相対パス" },
    "View original plan": { "zh-CN": "查阅原计划", "ja-JP": "元のプランを表示" },
    "Plan kind": { "zh-CN": "计划类型", "ja-JP": "プランの種類" },
    "Upgrade": { "zh-CN": "升级", "ja-JP": "アップグレード" },
    "Mixed package changes": { "zh-CN": "批量更改软件包", "ja-JP": "パッケージの一括変更" },
    "Custom package plan": { "zh-CN": "自定义软件包计划", "ja-JP": "カスタムパッケージプラン" },
    "Review package plan": { "zh-CN": "查看软件包计划", "ja-JP": "パッケージプランを確認" },
    "Package action": { "zh-CN": "软件包操作", "ja-JP": "パッケージの操作" },
    "Prerelease policy": { "zh-CN": "预发布版本选择", "ja-JP": "プレリリース版の選択" },
    "Stable versions only": { "zh-CN": "仅稳定版", "ja-JP": "安定版のみ" },
    "Include prerelease versions": { "zh-CN": "包含预发布版本", "ja-JP": "プレリリース版を含める" },
    "Refresh all projects": { "zh-CN": "刷新全部项目", "ja-JP": "すべてのプロジェクトを更新" },
    "Refreshing all projects": { "zh-CN": "正在刷新全部项目", "ja-JP": "すべてのプロジェクトを更新中" },
    "Refresh failed": { "zh-CN": "刷新失败", "ja-JP": "更新に失敗しました" },
    "Enable extension": { "zh-CN": "启用扩展", "ja-JP": "拡張機能を有効化" },
    "Read active Unity sessions": { "zh-CN": "读取正在运行的 Unity 会话", "ja-JP": "実行中の Unity セッションを読み取る" },
    "Observe which registered projects are open in Unity.": { "zh-CN": "读取已在 Unity 中打开的登记项目。", "ja-JP": "Unity で開いている登録済みプロジェクトを確認します。" },
    "Connect to local applications": { "zh-CN": "连接本机应用", "ja-JP": "ローカルアプリへの接続" },
    "Local application access": { "zh-CN": "本机应用访问", "ja-JP": "ローカルアプリへのアクセス" },
    "Connect only to the local applications approved when enabling this extension.": { "zh-CN": "只连接启用扩展时已批准的本机应用。", "ja-JP": "拡張機能の有効化時に許可したローカルアプリだけに接続します。" },
    "Attachments": { "zh-CN": "附件", "ja-JP": "添付ファイル" },
    "No attachments": { "zh-CN": "没有附件", "ja-JP": "添付ファイルはありません" },
    "Remove {name}": { "zh-CN": "移除 {name}", "ja-JP": "{name} を削除" },
    "Source file": { "zh-CN": "源文件", "ja-JP": "元ファイル" },
    "Path in template": { "zh-CN": "模板内路径", "ja-JP": "テンプレート内のパス" },
    "Remove attachment": { "zh-CN": "移除附件", "ja-JP": "添付ファイルを削除" },
    "Add attachment": { "zh-CN": "添加附件", "ja-JP": "添付ファイルを追加" },
    "Read MCP subscription streams": { "zh-CN": "读取 MCP 订阅流", "ja-JP": "MCP サブスクリプションの読み取り" },
    "View adapter-reported MCP notification streams.": { "zh-CN": "查看适配器上报的 MCP 通知订阅流。", "ja-JP": "アダプターが報告する MCP 通知ストリームを表示します。" },
    "Declared CLI commands": {"zh-CN": "声明的 CLI 命令", "ja-JP": "宣言された CLI コマンド"},
    "Declared MCP tools": {"zh-CN":"声明的 MCP 工具","ja-JP":"宣言された MCP ツール"},
    "Read or compute": {"zh-CN":"读取或计算","ja-JP":"読み取りまたは計算"},
    "Creates a review plan": {"zh-CN":"生成待审阅计划","ja-JP":"確認用の計画を作成"},
    "Applies the confirmed plan": {"zh-CN":"应用已确认的计划","ja-JP":"確認済みの計画を適用"},
    "Requests task cancellation": {"zh-CN":"请求取消任务","ja-JP":"タスクのキャンセルを要求"},
    "Read repositories": {"zh-CN": "读取仓库", "ja-JP": "リポジトリの読み取り"},
    "Read package information": {"zh-CN": "读取软件包信息", "ja-JP": "パッケージ情報の読み取り"},
    "Change project packages": {"zh-CN": "修改项目软件包", "ja-JP": "プロジェクトのパッケージを変更"},
    "Read operation results": {"zh-CN": "读取任务结果", "ja-JP": "タスク結果の読み取り"},
    "Cancel operations": {"zh-CN": "取消任务", "ja-JP": "タスクをキャンセル"},
    "Read repository and package source information.": {"zh-CN": "读取仓库和软件包来源信息。", "ja-JP": "リポジトリとパッケージの参照元情報を読み取ります。"},
    "Read available packages and prepare package change plans.": {"zh-CN": "读取可用软件包并生成软件包变更计划。", "ja-JP": "利用可能なパッケージを読み取り、変更計画を作成します。"},
    "Apply explicitly confirmed package change plans to current and future projects.": {"zh-CN": "对当前及以后登记的项目应用明确确认的软件包变更计划。", "ja-JP": "現在および今後登録されるプロジェクトに、明示的に確認された変更計画を適用します。"},
    "Read the invoking client’s operation status and results.": {"zh-CN": "读取调用客户端自己的任务状态和结果。", "ja-JP": "呼び出したクライアント自身のタスク状態と結果を読み取ります。"},
    "Request cancellation of the invoking client’s operations.": {"zh-CN": "请求取消调用客户端自己的任务。", "ja-JP": "呼び出したクライアント自身のタスクのキャンセルを要求します。"},

    "Manually select": { "zh-CN": "手动选择", "ja-JP": "手動で選択" },
    "Searching for Unity installations…": { "zh-CN": "正在查找 Unity 安装…", "ja-JP": "Unity のインストールを検索中…" },
    "Selecting Unity Editor…": { "zh-CN": "正在选择 Unity Editor…", "ja-JP": "Unity Editor を選択中…" },
    "Registering Unity installation…": { "zh-CN": "正在登记 Unity 安装…", "ja-JP": "Unity のインストールを登録中…" },
    "Overwrite existing repository configuration": {"zh-CN":"覆盖已有存储库配置", "ja-JP":"既存のリポジトリ設定を上書き"},
    "{count} new repositories will be added. Existing repository configuration is kept.": {"zh-CN":"将添加 {count} 个新存储库，已有存储库配置会保留。", "ja-JP":"新しいリポジトリを {count} 件追加します。既存の設定は保持します。"},
    "Entry {line}": {"zh-CN":"条目 {line}", "ja-JP":"項目 {line}"},
    "Update configuration": {"zh-CN":"更新配置", "ja-JP":"設定を更新"},
    "Resources provided when enabled": {"zh-CN": "启用后提供的资源", "ja-JP": "有効化後に提供されるリソース"},
    "Project templates": {"zh-CN": "项目模板", "ja-JP": "プロジェクトテンプレート"},
    "Include intrinsic repositories": {"zh-CN": "包含固有来源", "ja-JP": "固有リポジトリを含める"},
    "Import an ALCOMD repository configuration file or a legacy text list. Configuration files also restore names, ordering and package switches. Other repositories are kept.": {"zh-CN": "导入 ALCOMD 存储库配置文件或旧版文本列表。配置文件也会恢复名称、顺序和软件包开关，其他存储库会保留。", "ja-JP": "ALCOMD のリポジトリ設定ファイルまたは従来のテキスト一覧をインポートします。設定ファイルでは名前、順序、パッケージの有効状態も復元し、ほかのリポジトリは保持します。"},
    "Apply {count} repository configurations": {"zh-CN": "应用 {count} 个存储库配置", "ja-JP": "{count} 件のリポジトリ設定を適用"},
    "{count} repository configurations will be applied. Repositories absent from the file are kept.": {"zh-CN": "将应用 {count} 个存储库配置，文件中未包含的存储库会保留。", "ja-JP": "{count} 件のリポジトリ設定を適用します。ファイルにないリポジトリは保持します。"},
    "Added: {added} · Updated: {updated} · Failed: {failed} · Unknown: {unknown} · Not processed: {pending}": {"zh-CN": "已添加：{added} · 已更新：{updated} · 失败：{failed} · 未知：{unknown} · 未处理：{pending}", "ja-JP": "追加：{added} · 更新：{updated} · 失敗：{failed} · 不明：{unknown} · 未処理：{pending}"},
    "{count} packages disabled": {"zh-CN": "{count} 个软件包已关闭", "ja-JP": "{count} 個のパッケージを無効化"},
    "Includes repository sources, display names, order, enabled states and package switches.": {"zh-CN": "包含存储库来源、显示名、顺序、启用状态和软件包开关。", "ja-JP": "リポジトリの参照元、表示名、順序、有効状態、パッケージの切り替え設定を含みます。"},
    "Could not prepare package changes": {"zh-CN": "无法准备软件包变更", "ja-JP": "パッケージの変更を準備できませんでした"},
    "accepted": {"zh-CN": "任务已创建", "ja-JP": "タスクを作成しました"},
    "preflight complete": {"zh-CN": "执行前检查完成", "ja-JP": "実行前の確認が完了しました"},
    "quarantine intent": {"zh-CN": "正在准备移除目录", "ja-JP": "ディレクトリの削除を準備中"},
    "root quarantined": {"zh-CN": "待删除目录已隔离", "ja-JP": "削除対象のディレクトリを隔離しました"},
    "registry commit intent": {"zh-CN": "正在更新项目列表", "ja-JP": "プロジェクト一覧を更新中"},
    "inventory ready": {"zh-CN": "文件清单已整理", "ja-JP": "ファイル一覧を準備しました"},
    "archiving": {"zh-CN": "正在创建归档", "ja-JP": "アーカイブを作成中"},
    "archive ready": {"zh-CN": "归档已准备好", "ja-JP": "アーカイブの準備が完了しました"},
    "publish intent": {"zh-CN": "正在保存结果", "ja-JP": "結果を保存中"},
    "archive published": {"zh-CN": "归档已保存", "ja-JP": "アーカイブを保存しました"},
    "archive verified": {"zh-CN": "归档校验通过", "ja-JP": "アーカイブの検証が完了しました"},
    "extracting": {"zh-CN": "正在解压", "ja-JP": "展開中"},
    "staging": {"zh-CN": "正在准备文件", "ja-JP": "ファイルを準備中"},
    "staging complete": {"zh-CN": "文件已准备好", "ja-JP": "ファイルの準備が完了しました"},
    "target published": {"zh-CN": "目标文件已保存", "ja-JP": "出力先にファイルを保存しました"},
    "project registry commit intent": {"zh-CN": "正在登记项目", "ja-JP": "プロジェクトを登録中"},
    "extracted": {"zh-CN": "解压完成", "ja-JP": "展開が完了しました"},
    "prepared": {"zh-CN": "准备完成", "ja-JP": "準備が完了しました"},
    "packages replaced": {"zh-CN": "软件包已替换", "ja-JP": "パッケージを置き換えました"},
    "vpm manifest committed": {"zh-CN": "软件包清单已保存", "ja-JP": "パッケージ一覧を保存しました"},
    "filesystem committed": {"zh-CN": "文件变更已保存", "ja-JP": "ファイルの変更を保存しました"},
    "state committed": {"zh-CN": "任务结果已保存", "ja-JP": "タスクの結果を保存しました"},
    "deleting": {"zh-CN": "正在删除", "ja-JP": "削除中"},
    "cleanup complete": {"zh-CN": "清理完成", "ja-JP": "クリーンアップが完了しました"},
    "rolling back": {"zh-CN": "正在撤销变更", "ja-JP": "変更を取り消し中"},
    "rolled back": {"zh-CN": "变更已撤销", "ja-JP": "変更を取り消しました"},
    "recovery required": {"zh-CN": "需要恢复", "ja-JP": "復旧が必要です"},
    "Extension uninstalled.": { "zh-CN": "扩展已卸载。", "ja-JP": "拡張機能をアンインストールしました。" },
    "Minimize": { "zh-CN": "最小化", "ja-JP": "最小化" },
    "Task completed.": { "zh-CN": "任务已完成。", "ja-JP": "タスクが完了しました。" },
    "You can minimize this window and follow progress in Tasks.": { "zh-CN": "可最小化此窗口，在任务视图中查看进度。", "ja-JP": "このウィンドウを最小化し、タスク画面で進行状況を確認できます。" },
    "Back to packages": { "zh-CN": "返回软件包列表", "ja-JP": "パッケージ一覧に戻る" },
    "Prerelease": { "zh-CN": "预发行版", "ja-JP": "プレリリース" },
    "Remove {package}.": { "zh-CN": "移除 {package}。", "ja-JP": "{package} を削除します。" },
    "Change {package}.": { "zh-CN": "更改 {package}。", "ja-JP": "{package} を変更します。" },
    "Install {package} ({version}).": { "zh-CN": "安装 {package}（{version}）。", "ja-JP": "{package}（{version}）をインストールします。" },
    "Reinstall {package} ({version}).": { "zh-CN": "重新安装 {package}（{version}）。", "ja-JP": "{package}（{version}）を再インストールします。" },
    "Change {package}: {versions}.": { "zh-CN": "更改 {package}：{versions}。", "ja-JP": "{package} を変更します：{versions}。" },
    "These packages still need {package}: {dependents}.": { "zh-CN": "以下软件包仍需要 {package}：{dependents}。", "ja-JP": "次のパッケージは引き続き {package} を必要とします：{dependents}。" },
    "Network": { "zh-CN": "网络", "ja-JP": "ネットワーク" },
    "Global proxy": { "zh-CN": "全局代理", "ja-JP": "グローバルプロキシ" },
    "Follow system proxy": { "zh-CN": "跟随系统代理", "ja-JP": "システムプロキシに従う" },
    "Do not use a proxy": { "zh-CN": "不使用代理", "ja-JP": "プロキシを使用しない" },
    "Custom proxy": { "zh-CN": "自定义代理", "ja-JP": "カスタムプロキシ" },
    "Proxy address": { "zh-CN": "代理地址", "ja-JP": "プロキシアドレス" },
    "Enter an HTTP or HTTPS proxy address, such as http://127.0.0.1:7890.": { "zh-CN": "请输入 HTTP 或 HTTPS 代理地址，例如 http://127.0.0.1:7890。", "ja-JP": "http://127.0.0.1:7890 のような HTTP または HTTPS プロキシアドレスを入力してください。" },
    "VCC links": { "zh-CN": "VCC 链接", "ja-JP": "VCC リンク" },
    "Associations": { "zh-CN": "关联", "ja-JP": "関連付け" },
    "Desktop associations": { "zh-CN": "桌面关联", "ja-JP": "デスクトップの関連付け" },
    "Desktop association status is available in the desktop app.": { "zh-CN": "请在桌面应用中查看本机的关联状态。", "ja-JP": "関連付けの状態はデスクトップアプリで確認できます。" },
    "Link protocols": { "zh-CN": "链接协议", "ja-JP": "リンクのプロトコル" },
    "File associations": { "zh-CN": "文件关联", "ja-JP": "ファイルの関連付け" },
    "Repository list": { "zh-CN": "仓库清单", "ja-JP": "リポジトリ一覧" },
    "ALCOM (vrc-get)": { "zh-CN": "ALCOM（vrc-get）", "ja-JP": "ALCOM（vrc-get）" },
    "ALCOM repository list": { "zh-CN": "ALCOM 仓库清单", "ja-JP": "ALCOM のリポジトリ一覧" },
    "ALCOM project template": { "zh-CN": "ALCOM 工程模板", "ja-JP": "ALCOM のプロジェクトテンプレート" },
    "Refresh association status": { "zh-CN": "刷新关联状态", "ja-JP": "関連付けの状態を更新" },
    "Open default apps settings": { "zh-CN": "打开系统默认应用设置", "ja-JP": "既定のアプリ設定を開く" },
    "Desktop association status could not be read.": { "zh-CN": "无法读取本机的关联状态。", "ja-JP": "デスクトップの関連付けの状態を取得できませんでした。" },
    "Checking desktop associations…": { "zh-CN": "正在检查本机关联…", "ja-JP": "デスクトップの関連付けを確認しています…" },
    "ALCOMD is the default": { "zh-CN": "默认使用 ALCOMD", "ja-JP": "ALCOMD が既定" },
    "Another app is the default": { "zh-CN": "默认使用其他应用", "ja-JP": "別のアプリが既定" },
    "No default app": { "zh-CN": "没有默认应用", "ja-JP": "既定のアプリなし" },
    "Default app could not be verified": { "zh-CN": "无法核实默认应用", "ja-JP": "既定のアプリを確認できませんでした" },
    "ALCOMD is registered": { "zh-CN": "ALCOMD 已注册", "ja-JP": "ALCOMD は登録済み" },
    "ALCOMD is not registered": { "zh-CN": "ALCOMD 未注册", "ja-JP": "ALCOMD は未登録" },
    "VCC link registration failed.": { "zh-CN": "无法注册 VCC 链接。", "ja-JP": "VCC リンクを登録できませんでした。" },
    "Default apps settings could not be opened.": { "zh-CN": "无法打开系统默认应用设置。", "ja-JP": "既定のアプリ設定を開けませんでした。" },
    "Handle VCC links": { "zh-CN": "处理 VCC 链接", "ja-JP": "VCC リンクを処理する" },
    "Register ALCOMD for VCC links": { "zh-CN": "注册 ALCOMD 处理 VCC 链接", "ja-JP": "VCC リンクの処理に ALCOMD を登録" },
    "Authentication": { "zh-CN": "认证", "ja-JP": "認証" },
    "Save name": { "zh-CN": "保存名称", "ja-JP": "名前を保存" },
    "Leave blank to use the default name.": { "zh-CN": "留空则使用默认名称。", "ja-JP": "空欄にすると既定の名前が使われます。" },
    "Show packages from {name}": { "zh-CN": "显示 {name} 的软件包", "ja-JP": "{name} のパッケージを表示" },
    "Repository authentication": { "zh-CN": "存储库认证", "ja-JP": "リポジトリの認証" },
    "Uses authentication": { "zh-CN": "使用认证", "ja-JP": "認証を使用" },
    "Header name": { "zh-CN": "请求头名称", "ja-JP": "ヘッダー名" },
    "Request header names must be unique, regardless of case.": { "zh-CN": "请求头名称不区分大小写，不能重复。", "ja-JP": "大文字と小文字を区別せず、同じヘッダー名は重複できません。" },
    "Header value": { "zh-CN": "请求头值", "ja-JP": "ヘッダー値" },
    "Add request header": { "zh-CN": "添加请求头", "ja-JP": "リクエストヘッダーを追加" },
    "Remove request header": { "zh-CN": "移除请求头", "ja-JP": "リクエストヘッダーを削除" },
    "Clear authentication": { "zh-CN": "清除认证", "ja-JP": "認証を解除" },
    "No template": { "zh-CN": "不使用模板", "ja-JP": "テンプレートを使用しない" },
    "Edit template": { "zh-CN": "编辑模板", "ja-JP": "テンプレートを編集" },
    "Save template": { "zh-CN": "保存模板", "ja-JP": "テンプレートを保存" },
    "Create template from project": { "zh-CN": "从项目创建模板", "ja-JP": "プロジェクトからテンプレートを作成" },
    "Import template": { "zh-CN": "导入模板", "ja-JP": "テンプレートをインポート" },
    "Export template": { "zh-CN": "导出模板", "ja-JP": "テンプレートをエクスポート" },
    "Replace template": { "zh-CN": "替换模板", "ja-JP": "テンプレートを置き換え" },
    "More template creation options": { "zh-CN": "更多模板创建选项", "ja-JP": "テンプレート作成のその他の操作" },
    "Template source": { "zh-CN": "模板来源", "ja-JP": "テンプレートのソース" },
    "Template name": { "zh-CN": "模板名称", "ja-JP": "テンプレート名" },
    "User template": { "zh-CN": "用户模板", "ja-JP": "ユーザーテンプレート" },
    "Template file": { "zh-CN": "模板文件", "ja-JP": "テンプレートファイル" },
    "Drop a file here or click to select": { "zh-CN": "拖放文件到此处，或点击选择", "ja-JP": "ここにファイルをドロップするか、クリックして選択" },
    "Release to select the file": { "zh-CN": "松开以选择文件", "ja-JP": "ドロップしてファイルを選択" },
    "Enter or paste a file path": { "zh-CN": "输入或粘贴文件路径", "ja-JP": "ファイルのパスを入力または貼り付け" },
    "Select one file at a time.": { "zh-CN": "一次只能选择一个文件。", "ja-JP": "ファイルは一度に1つだけ選択できます。" },
    "Could not select the file.": { "zh-CN": "无法选择文件。", "ja-JP": "ファイルを選択できませんでした。" },
    "Drop a folder here or click to select": { "zh-CN": "拖放文件夹到此处，或点击选择", "ja-JP": "ここにフォルダーをドロップするか、クリックして選択" },
    "Release to select the folder": { "zh-CN": "松开以选择文件夹", "ja-JP": "ドロップしてフォルダーを選択" },
    "Enter or paste a folder path": { "zh-CN": "输入或粘贴文件夹路径", "ja-JP": "フォルダーのパスを入力または貼り付け" },
    "Select one folder at a time.": { "zh-CN": "一次只能选择一个文件夹。", "ja-JP": "フォルダーは一度に1つだけ選択できます。" },
    "Could not select the folder.": { "zh-CN": "无法选择文件夹。", "ja-JP": "フォルダーを選択できませんでした。" },
    "Repository list file": { "zh-CN": "仓库列表文件", "ja-JP": "リポジトリ一覧ファイル" },
    "Review list": { "zh-CN": "查看列表", "ja-JP": "一覧を確認" },
    "File name": { "zh-CN": "文件名", "ja-JP": "ファイル名" },
    "Destination file": { "zh-CN": "目标文件", "ja-JP": "保存先ファイル" },
    "Include project assets": { "zh-CN": "包含项目资产", "ja-JP": "プロジェクトのアセットを含める" },
    "Lock package versions": { "zh-CN": "锁定软件包版本", "ja-JP": "パッケージのバージョンを固定" },
    "Replace the contents of {name}?": { "zh-CN": "替换 {name} 的内容？", "ja-JP": "{name} の内容を置き換えますか？" },
    "For example, com.example.my-template": { "zh-CN": "例如 com.example.my-template", "ja-JP": "例：com.example.my-template" },
    "Package ID": { "zh-CN": "软件包 ID", "ja-JP": "パッケージ ID" },
    "Version range": { "zh-CN": "版本范围", "ja-JP": "バージョン範囲" },
    "Add package": { "zh-CN": "添加软件包", "ja-JP": "パッケージを追加" },
    "Remove package": { "zh-CN": "移除软件包", "ja-JP": "パッケージを削除" },
    "The selected template changed. Select it again.": { "zh-CN": "所选模板已变化，请重新选择。", "ja-JP": "選択したテンプレートが変更されました。選び直してください。" },
    "Retry with the same details to recover the original creation request.": { "zh-CN": "使用相同信息重试，可找回原创建请求。", "ja-JP": "元の作成リクエストを取得するには、同じ内容で再試行してください。" },
    "Publisher confirmation required": { "zh-CN": "请确认扩展发布者", "ja-JP": "拡張機能の発行元を確認してください" },
    "Error code": { "zh-CN": "错误标识", "ja-JP": "エラーコード" },
    "Requested permissions": { "zh-CN": "申请的权限", "ja-JP": "要求する権限" },
    "Required permissions": { "zh-CN": "必需权限", "ja-JP": "必須の権限" },
    "Optional permissions": { "zh-CN": "可选权限", "ja-JP": "任意の権限" },
    "Allowed permissions": { "zh-CN": "已允许的权限", "ja-JP": "許可済みの権限" },
    "No permissions requested": { "zh-CN": "未申请权限", "ja-JP": "要求する権限はありません" },
    "No permissions granted": { "zh-CN": "尚未授予权限", "ja-JP": "許可済みの権限はありません" },
    "Run in background": { "zh-CN": "后台运行", "ja-JP": "バックグラウンドで実行" },
    "Read projects": { "zh-CN": "读取项目", "ja-JP": "プロジェクトの読み取り" },
    "Save project templates": { "zh-CN": "保存项目模板", "ja-JP": "プロジェクトテンプレートの保存" },
    "Add repositories": { "zh-CN": "添加仓库", "ja-JP": "リポジトリの追加" },
    "Read MCP Core connections": { "zh-CN": "读取 MCP 的 Core 连接", "ja-JP": "MCP の Core 接続を読み取る" },
    "Read MCP Core calls": { "zh-CN": "读取 MCP 的 Core 调用", "ja-JP": "MCP の Core 呼び出しを読み取る" },
    "View all MCP clients’ connections to Core.": { "zh-CN": "查看所有 MCP 客户端连接 Core 的情况。", "ja-JP": "すべての MCP クライアントの Core 接続を表示します。" },
    "View Core calls currently executing for all MCP clients.": { "zh-CN": "查看所有 MCP 客户端正在执行的 Core 调用。", "ja-JP": "すべての MCP クライアントが実行中の Core 呼び出しを表示します。" },
    "Read MCP clients": { "zh-CN": "读取 MCP 客户端", "ja-JP": "MCP クライアントの読み取り" },
    "Allowed": { "zh-CN": "已允许", "ja-JP": "許可済み" },
    "Not allowed": { "zh-CN": "未允许", "ja-JP": "未許可" },
    "Allow": { "zh-CN": "允许", "ja-JP": "許可" },
    "Required to enable": { "zh-CN": "启用前需要允许此项", "ja-JP": "有効化にはこの許可が必要です" },
    "Run background tasks when this extension's page is closed.": { "zh-CN": "关闭扩展页面后，仍可运行后台任务。", "ja-JP": "拡張機能のページを閉じてもバックグラウンドで実行します。" },
    "View basic information about all current and future projects.": { "zh-CN": "查看所有现有及以后新建项目的基本信息。", "ja-JP": "現在および今後作成するすべてのプロジェクトの基本情報を表示します。" },
    "Save templates from this extension to your project template library.": { "zh-CN": "将此扩展中的模板保存到你的项目模板库。", "ja-JP": "この拡張機能のテンプレートをプロジェクトテンプレートライブラリに保存します。" },
    "Add repositories that you can manage in ALCOMD.": { "zh-CN": "添加可由你在 ALCOMD 中管理的仓库。", "ja-JP": "ALCOMD で自分で管理できるリポジトリを追加します。" },
    "View all registered MCP clients and their grants.": { "zh-CN": "查看所有已登记的 MCP 客户端及其授权。", "ja-JP": "登録済みのすべてのMCPクライアントとその許可を表示します。" },
    "Create and permanently revoke MCP clients.": { "zh-CN": "可创建 MCP 客户端并永久撤销其连接。", "ja-JP": "MCP クライアントを作成し、接続を恒久的に失効させることができます。" },
    "This app cannot grant this permission.": { "zh-CN": "当前应用不支持授予此权限。", "ja-JP": "このアプリではこの権限を付与できません。" },
    "Manage MCP clients": { "zh-CN": "管理 MCP 客户端", "ja-JP": "MCP クライアントの管理" },
    "All MCP clients": { "zh-CN": "全部 MCP 客户端", "ja-JP": "すべての MCP クライアント" },
    "This permission can change grants and permanently revoke any MCP client.": { "zh-CN": "此权限允许修改授权及永久撤销任意 MCP 客户端。", "ja-JP": "この権限では、すべての MCP クライアントの許可を変更し、永久に失効させることができます。" },
    "Unknown permission: {permission}": { "zh-CN": "未知权限：{permission}", "ja-JP": "不明な権限：{permission}" },
    "This extension": { "zh-CN": "此扩展", "ja-JP": "この拡張機能" },
    "Select project": { "zh-CN": "选择项目", "ja-JP": "プロジェクトを選択" },
    "Project {id}": { "zh-CN": "项目 {id}", "ja-JP": "プロジェクト {id}" },
    "Permission details are unavailable from this Core.": { "zh-CN": "当前 Core 无法提供权限详情。", "ja-JP": "現在のCoreから権限の詳細を取得できません。" },
    "The permission change may have completed.": { "zh-CN": "权限变更可能已完成。", "ja-JP": "権限の変更は完了している可能性があります。" },
    "Recover extension": { "zh-CN": "恢复扩展", "ja-JP": "拡張機能を復旧" },
    "This extension is quarantined. Recovery rechecks its package and permissions before enabling it.": { "zh-CN": "此扩展已被隔离。恢复时会重新验证扩展包与权限，然后启用。", "ja-JP": "この拡張機能は隔離されています。復旧時にパッケージと権限を再検証してから有効にします。" },
    "Operation failed": { "zh-CN": "任务失败", "ja-JP": "操作に失敗しました" },
    "Open project": { "zh-CN": "打开项目", "ja-JP": "プロジェクトを開く" },
    "New list file name": { "zh-CN": "新列表文件名", "ja-JP": "新しい一覧ファイル名" },
    "Enter a file name without path separators or reserved characters.": { "zh-CN": "请输入文件名，不含路径分隔符或保留字符。", "ja-JP": "パス区切りや予約文字を含まないファイル名を入力してください。" },
    "Choose the destination folder. A new file with this name will be created there.": { "zh-CN": "请选择保存文件夹，应用会在其中创建上述新文件。", "ja-JP": "保存先フォルダーを選んでください。その中に指定した名前で新規ファイルを作成します。" },
    "Adding repositories…": { "zh-CN": "正在添加存储库…", "ja-JP": "リポジトリを追加中…" },
    "Downloading repository previews…": { "zh-CN": "正在下载并解析存储库…", "ja-JP": "リポジトリをダウンロードして解析中…" },
    "Review the repositories and packages before importing.": { "zh-CN": "请在导入前核对存储库和软件包。", "ja-JP": "インポートする前にリポジトリとパッケージを確認してください。" },
    "Retry failed repositories": { "zh-CN": "重试失败的存储库", "ja-JP": "失敗したリポジトリを再試行" },
    "Ready to add": { "zh-CN": "可添加", "ja-JP": "追加可能" },
    "Repository list actions": { "zh-CN": "存储库列表操作", "ja-JP": "リポジトリ一覧の操作" },
    "Import list": { "zh-CN": "导入列表", "ja-JP": "一覧をインポート" },
    "Export list": { "zh-CN": "导出列表", "ja-JP": "一覧をエクスポート" },
    "Append repositories from a UTF-8 list. One HTTP(S) URL per line; # starts a comment. Existing repositories are kept.": { "zh-CN": "从 UTF-8 列表追加存储库。每行一个 HTTP(S) 网址，# 后为注释。保留现有存储库。", "ja-JP": "UTF-8の一覧から追加します。1行に1つのHTTP(S) URLを記載し、#以降はコメントです。既存の登録は保持します。" },
    "{count} entries · {ignored} blank or comment lines": { "zh-CN": "{count} 条记录 · {ignored} 行空白或注释", "ja-JP": "{count}件 · 空行・コメント{ignored}行" },
    "Added: {added} · Failed: {failed} · Unknown: {unknown} · Not processed: {pending}": { "zh-CN": "已添加：{added} · 失败：{failed} · 未知：{unknown} · 未处理：{pending}", "ja-JP": "追加済み：{added} · 失敗：{failed} · 不明：{unknown} · 未処理：{pending}" },
    "Completed additions are kept. Retry to recover the import result.": { "zh-CN": "已添加的仓库会保留。重试可取回这次导入的结果。", "ja-JP": "追加済みのリポジトリは保持されます。再試行して今回のインポート結果を取得できます。" },
    "Completed additions are kept. Check the repository list before importing again.": { "zh-CN": "已添加的存储库会保留。再次导入前请核对存储库列表。", "ja-JP": "追加済みのリポジトリは保持されます。再インポートの前にリポジトリ一覧を確認してください。" },
    "Line {line}": { "zh-CN": "第 {line} 行", "ja-JP": "{line}行目" },
    "To import": { "zh-CN": "待导入", "ja-JP": "インポート対象" },
    "Already added": { "zh-CN": "已存在", "ja-JP": "追加済み" },
    "Duplicate": { "zh-CN": "重复", "ja-JP": "重複" },
    "Invalid": { "zh-CN": "无效", "ja-JP": "無効" },
    "Unsupported": { "zh-CN": "不支持", "ja-JP": "未対応" },
    "Not processed": { "zh-CN": "未处理", "ja-JP": "未処理" },
    "Failed": { "zh-CN": "失败", "ja-JP": "失敗" },
    "Result unknown": { "zh-CN": "结果未知", "ja-JP": "結果不明" },
    "Repository list progress": { "zh-CN": "存储库列表进度", "ja-JP": "リポジトリ一覧の進行状況" },
    "{count} requests completed": { "zh-CN": "已完成 {count} 个请求", "ja-JP": "{count}件のリクエストが完了" },
    "Stop after current request": { "zh-CN": "当前请求后停止", "ja-JP": "現在のリクエスト後に停止" },
    "Stop import": { "zh-CN": "停止导入", "ja-JP": "インポートを停止" },
    "Stopping import…": { "zh-CN": "正在停止导入…", "ja-JP": "インポートを停止中…" },
    "Add {count} repositories": { "zh-CN": "添加 {count} 个存储库", "ja-JP": "{count}件のリポジトリを追加" },
    "The file already exists and was preserved. Choose another file name.": { "zh-CN": "文件已存在并已保留，请选择其他文件名。", "ja-JP": "既存のファイルは保持されました。別のファイル名を選んでください。" },
    "The repository snapshot changed. Preview again before saving.": { "zh-CN": "存储库快照已变化，请重新预览后保存。", "ja-JP": "リポジトリのスナップショットが変わりました。再度プレビューしてから保存してください。" },
    "{count} repositories can be exported · {bytes} bytes": {"zh-CN": "可导出 {count} 个存储库 · {bytes} 字节", "ja-JP": "エクスポート可能なリポジトリ {count} 件 · {bytes} バイト"},
    "This file can contain repository credentials in plain text, including authentication headers. Keep it private.": { "zh-CN": "文件可能包含明文存储库凭据，包括认证请求头。请妥善保管。", "ja-JP": "ファイルには認証ヘッダーなどのリポジトリ認証情報が平文で含まれる場合があります。取り扱いにご注意ください。" },
    "Only a new file can be created. Existing files are preserved; choose a different name if the destination exists.": { "zh-CN": "仅创建新文件。保留现有文件；目标已存在时请另选名称。", "ja-JP": "新規ファイルのみ作成できます。既存ファイルは保持するため、同名ファイルがある場合は別名を選んでください。" },
    "I have reviewed the export scope and understand the file can contain credentials.": { "zh-CN": "我已核对导出范围，并了解文件可能包含凭据。", "ja-JP": "エクスポート範囲を確認し、ファイルに認証情報が含まれる可能性があることを理解しました。" },
    "Saved {count} repositories ({bytes} bytes).": { "zh-CN": "已保存 {count} 个存储库（{bytes} 字节）。", "ja-JP": "{count}件のリポジトリ（{bytes}バイト）を保存しました。" },
    "Preview again": { "zh-CN": "重新预览", "ja-JP": "再プレビュー" },
    "Save new list file": { "zh-CN": "保存新列表文件", "ja-JP": "新しい一覧ファイルを保存" },
    "Local source cannot be represented by this URL list.": { "zh-CN": "该网址列表无法表达本地来源。", "ja-JP": "このURL一覧ではローカルソースを表現できません。" },
    "Authentication settings cannot be represented by this URL list.": { "zh-CN": "该网址列表无法表达认证设置。", "ja-JP": "このURL一覧では認証設定を表現できません。" },
    "This source cannot be represented by this URL list.": { "zh-CN": "该网址列表无法表达此来源。", "ja-JP": "このURL一覧ではこのソースを表現できません。" },
    "Check the repository URL or manifest path.": {
        "zh-CN": "请检查存储库网址或清单路径。",
        "ja-JP": "リポジトリのURLまたはマニフェストのパスを確認してください。"
    },
    "Repository refresh failed": {
        "zh-CN": "存储库刷新失败",
        "ja-JP": "リポジトリの更新に失敗しました"
    },
    "The last available packages are still shown. Check the source and retry.": {
        "zh-CN": "仍保留上次可用的软件包。请检查来源后重试。",
        "ja-JP": "前回取得したパッケージを引き続き表示しています。取得元を確認して再試行してください。"
    },
    "Refresh list": {
        "zh-CN": "刷新列表",
        "ja-JP": "一覧を更新"
    },
    "Favorite could not be updated": {
        "zh-CN": "无法更新收藏",
        "ja-JP": "お気に入りを更新できませんでした"
    },
    "User Package enrolled.": {
        "zh-CN": "已登记用户软件包。",
        "ja-JP": "ユーザーパッケージを登録しました。"
    },
    "User Package enrollment failed": {
        "zh-CN": "用户软件包登记失败",
        "ja-JP": "ユーザーパッケージの登録に失敗しました"
    },
    "User Package refreshed.": {
        "zh-CN": "已刷新用户软件包。",
        "ja-JP": "ユーザーパッケージを更新しました。"
    },
    "Enrollment removed. The source folder was not deleted.": {
        "zh-CN": "已取消登记，源目录未删除。",
        "ja-JP": "登録を解除しました。元のフォルダーは削除されていません。"
    },
    "User Package refresh failed": {
        "zh-CN": "用户软件包刷新失败",
        "ja-JP": "ユーザーパッケージの更新に失敗しました"
    },
    "Hide details": {
        "zh-CN": "收起详情",
        "ja-JP": "詳細を隠す"
    },
    "The request could not be completed. Review the details before trying again.": {
        "zh-CN": "未能完成请求。请查看详情后重试。",
        "ja-JP": "リクエストを完了できませんでした。詳細を確認して再試行してください。"
    },
    " · Diagnostic ID {id}": {
        "zh-CN": " · 诊断 ID {id}",
        "ja-JP": " · 診断ID {id}"
    },
    "{title} progress": {
        "zh-CN": "{title}进度",
        "ja-JP": "{title}の進捗"
    },
    "{version} → Removed": {
        "zh-CN": "{version} → 已删除",
        "ja-JP": "{version} → 削除"
    },
    "Action:": {
        "zh-CN": "操作：",
        "ja-JP": "操作："
    },
    "Additional arguments": {
        "zh-CN": "附加参数",
        "ja-JP": "追加の引数"
    },
    "ALCOMD could not complete the package changes. Try again.": {
        "zh-CN": "ALCOMD 无法完成软件包更改，请重试。",
        "ja-JP": "ALCOMDはパッケージの変更を完了できませんでした。再試行してください。"
    },
    "ALCOMD will inspect the selected root and add it to the per-user registry.": {
        "zh-CN": "ALCOMD 将检查所选路径，并将项目添加到当前用户的项目列表。",
        "ja-JP": "ALCOMDは選択したパスを検証し、現在のユーザーのプロジェクト一覧に追加します。"
    },
    "Apply changes": {
        "zh-CN": "应用更改",
        "ja-JP": "変更を適用"
    },
    "Apply package changes?": {
        "zh-CN": "应用软件包更改？",
        "ja-JP": "パッケージの変更を適用しますか？"
    },
    "Apply reviewed plan": {
        "zh-CN": "应用已确认的计划",
        "ja-JP": "確認済みのプランを適用"
    },
    "Back up {name}.": {
        "zh-CN": "备份 {name}。",
        "ja-JP": "{name}をバックアップします。"
    },
    "Browse…": {
        "zh-CN": "浏览…",
        "ja-JP": "参照…"
    },
    "Cancel operation": {
        "zh-CN": "取消任务",
        "ja-JP": "タスクをキャンセル"
    },
    "Cancellation is cooperative. The operation remains authoritative until the daemon reports a terminal state.": {
        "zh-CN": "取消请求将由任务协作处理。在后台服务报告终止状态之前，任务仍可能继续运行。",
        "ja-JP": "キャンセルはタスクの処理状況に従います。バックグラウンドサービスが終了状態を報告するまで、タスクは実行を継続する場合があります。"
    },
    "Cancellation requested.": {
        "zh-CN": "已请求取消。",
        "ja-JP": "キャンセルを要求しました。"
    },
    "cancelled": {
        "zh-CN": "已取消",
        "ja-JP": "キャンセル済み"
    },
    "cancelling": {
        "zh-CN": "正在取消",
        "ja-JP": "キャンセル中"
    },
    "Change version": {
        "zh-CN": "更改版本",
        "ja-JP": "バージョンを変更"
    },
    "china variant change": {
        "zh-CN": "中国版与国际版切换",
        "ja-JP": "中国版と国際版の変更"
    },
    "Choose a project": {
        "zh-CN": "选择项目",
        "ja-JP": "プロジェクトを選択"
    },
    "Choose an installation": {
        "zh-CN": "选择安装",
        "ja-JP": "インストールを選択"
    },
    "Choose the Unity installation for this launch.": {
        "zh-CN": "选择本次启动使用的 Unity。",
        "ja-JP": "今回の起動に使用するUnityを選択してください。"
    },
    "Choose the Unity installation to use for this launch.": {
        "zh-CN": "选择本次启动使用的 Unity。",
        "ja-JP": "今回の起動に使用するUnityを選択してください。"
    },
    "Choose Unity {version} installation": {
        "zh-CN": "选择 Unity {version} 安装",
        "ja-JP": "Unity {version}のインストールを選択"
    },
    "Choose Unity for this launch": {
        "zh-CN": "选择本次启动使用的 Unity",
        "ja-JP": "今回の起動に使用するUnityを選択"
    },
    "Classification": {
        "zh-CN": "分类",
        "ja-JP": "分類"
    },
    "Clear launch arguments": {
        "zh-CN": "清除启动参数",
        "ja-JP": "起動引数を消去"
    },
    "Closing this dialog does not cancel the backup task.": {
        "zh-CN": "关闭此对话框不会取消备份任务。",
        "ja-JP": "このダイアログを閉じてもバックアップはキャンセルされません。"
    },
    "Closing this dialog does not cancel the restore task.": {
        "zh-CN": "关闭此对话框不会取消恢复任务。",
        "ja-JP": "このダイアログを閉じても復元はキャンセルされません。"
    },
    "Create install plan": {
        "zh-CN": "创建安装计划",
        "ja-JP": "インストールプランを作成"
    },
    "create project": {
        "zh-CN": "新建项目",
        "ja-JP": "プロジェクトを作成"
    },
    "Blank": { "zh-CN": "空白", "ja-JP": "空白" },
    "Base template": { "zh-CN": "基础模板", "ja-JP": "ベーステンプレート" },
    "Create template": {
        "zh-CN": "创建模板",
        "ja-JP": "テンプレートを作成"
    },
    "Create uninstall plan": {
        "zh-CN": "创建卸载计划",
        "ja-JP": "アンインストールプランを作成"
    },
    "Current · {version}": {
        "zh-CN": "当前 · {version}",
        "ja-JP": "現在 · {version}"
    },
    "Data": {
        "zh-CN": "数据",
        "ja-JP": "データ"
    },
    "delete data": {
        "zh-CN": "删除数据",
        "ja-JP": "データを削除"
    },
    "Delete extension-owned data during uninstall": {
        "zh-CN": "卸载时删除扩展自有数据",
        "ja-JP": "アンインストール時に拡張機能のデータを削除する"
    },
    "derive": {
        "zh-CN": "派生",
        "ja-JP": "作成"
    },
    "Description": {
        "zh-CN": "描述",
        "ja-JP": "説明"
    },
    "Disable": {
        "zh-CN": "停用",
        "ja-JP": "無効化"
    },
    "Discard plan": {
        "zh-CN": "放弃计划",
        "ja-JP": "プランを破棄"
    },
    "Discover and refresh": {
        "zh-CN": "查找并刷新",
        "ja-JP": "検出して更新"
    },
    "Display name": {
        "zh-CN": "显示名称",
        "ja-JP": "表示名"
    },
    "downgrade": {
        "zh-CN": "降级",
        "ja-JP": "ダウングレード"
    },
    "Enable": {
        "zh-CN": "启用",
        "ja-JP": "有効化"
    },
    "Exclude VPM packages": {
        "zh-CN": "排除 VPM 软件包",
        "ja-JP": "VPMパッケージを除外"
    },
    "Export": {
        "zh-CN": "导出",
        "ja-JP": "エクスポート"
    },
    "Export target": {
        "zh-CN": "导出路径",
        "ja-JP": "エクスポート先"
    },
    "Extension": {
        "zh-CN": "扩展",
        "ja-JP": "拡張機能"
    },
    "Extension disabled.": {
        "zh-CN": "已停用扩展。",
        "ja-JP": "拡張機能を無効にしました。"
    },
    "Extension enabled.": {
        "zh-CN": "已启用扩展。",
        "ja-JP": "拡張機能を有効にしました。"
    },
    "Extension install accepted.": {
        "zh-CN": "已接受扩展安装请求。",
        "ja-JP": "拡張機能のインストールを受け付けました。"
    },
    "Extension install input": {
        "zh-CN": "扩展安装信息",
        "ja-JP": "拡張機能のインストール情報"
    },
    "Extension management": {
        "zh-CN": "扩展管理",
        "ja-JP": "拡張機能の管理"
    },
    "Extension package": {
        "zh-CN": "扩展包",
        "ja-JP": "拡張機能パッケージ"
    },
    "Extension permissions": {
        "zh-CN": "扩展权限",
        "ja-JP": "拡張機能の権限"
    },
    "Extension uninstall accepted.": {
        "zh-CN": "已接受扩展卸载请求。",
        "ja-JP": "拡張機能のアンインストールを受け付けました。"
    },
    "failed": {
        "zh-CN": "失败",
        "ja-JP": "失敗"
    },
    "Fast": {
        "zh-CN": "快速",
        "ja-JP": "高速"
    },
    "Favorite {name}": {
        "zh-CN": "收藏 {name}",
        "ja-JP": "{name}をお気に入りに追加"
    },
    "Favorite updated.": {
        "zh-CN": "已更新收藏状态。",
        "ja-JP": "お気に入りを更新しました。"
    },
    "From": {
        "zh-CN": "从",
        "ja-JP": "変更前"
    },
    "Go back": {
        "zh-CN": "返回",
        "ja-JP": "戻る"
    },
    "Grant": {
        "zh-CN": "授予",
        "ja-JP": "付与"
    },
    "import": {
        "zh-CN": "导入",
        "ja-JP": "インポート"
    },
    "Installation to remove": {
        "zh-CN": "要删除的安装记录",
        "ja-JP": "削除する登録"
    },
    "interrupted": {
        "zh-CN": "已中断",
        "ja-JP": "中断"
    },
    "Load more projects": {
        "zh-CN": "加载更多项目",
        "ja-JP": "プロジェクトをさらに読み込む"
    },
    "Loading launch arguments…": {
        "zh-CN": "正在加载启动参数…",
        "ja-JP": "起動引数を読み込み中…"
    },
    "Loading projects…": {
        "zh-CN": "正在加载项目…",
        "ja-JP": "プロジェクトを読み込み中…"
    },
    "Local manifest": {
        "zh-CN": "本地清单",
        "ja-JP": "ローカルマニフェスト"
    },
    "Local manifest path": {
        "zh-CN": "本地清单路径",
        "ja-JP": "ローカルマニフェストのパス"
    },
    "major downgrade": {
        "zh-CN": "主版本降级",
        "ja-JP": "メジャーバージョンのダウングレード"
    },
    "major upgrade": {
        "zh-CN": "主版本升级",
        "ja-JP": "メジャーバージョンの更新"
    },
    "Manage permissions": {
        "zh-CN": "管理权限",
        "ja-JP": "権限を管理"
    },
    "Maximum": {
        "zh-CN": "最大压缩",
        "ja-JP": "最大圧縮"
    },
    "Migrate": {
        "zh-CN": "迁移",
        "ja-JP": "移行"
    },
    "Initialize VPM": {
        "zh-CN": "初始化 VPM",
        "ja-JP": "VPM を初期化"
    },
    "Create an empty VPM manifest. Existing packages stay as they are.": {
        "zh-CN": "创建空的 VPM 清单，保留现有软件包。",
        "ja-JP": "空の VPM マニフェストを作成します。既存のパッケージはそのままです。"
    },
    "Migrate Project Unity version": {
        "zh-CN": "迁移项目 Unity 版本",
        "ja-JP": "プロジェクトのUnityバージョンを移行"
    },
    "Migrate Project…": {
        "zh-CN": "迁移项目…",
        "ja-JP": "プロジェクトを移行…"
    },
    "Migration completed, but no exact Unity {version} installation is available.": {
        "zh-CN": "迁移已完成，但未找到版本完全匹配的 Unity {version} 安装。",
        "ja-JP": "移行は完了しましたが、完全に一致するUnity {version}が見つかりません。"
    },
    "Migration completed. Choose the Unity installation for this launch.": {
        "zh-CN": "迁移已完成，请选择本次启动使用的 Unity。",
        "ja-JP": "移行が完了しました。今回の起動に使用するUnityを選択してください。"
    },
    "Migration completed. Unity launch {state}.": {
        "zh-CN": "迁移已完成。Unity 启动状态：{state}。",
        "ja-JP": "移行が完了しました。Unityの起動状態：{state}。"
    },
    "More actions for {name}": {
        "zh-CN": "{name} 的更多操作",
        "ja-JP": "{name}のその他の操作"
    },
    "More than one source provides this package version. Choose a source and try again.": {
        "zh-CN": "多个来源提供此软件包版本。请选择来源后重试。",
        "ja-JP": "このパッケージのバージョンは複数のソースにあります。ソースを選択して再試行してください。"
    },
    "New directory": {
        "zh-CN": "新目录",
        "ja-JP": "新しいフォルダー"
    },
    "New directory name": {
        "zh-CN": "新目录名称",
        "ja-JP": "新しいフォルダー名"
    },
    "no change": {
        "zh-CN": "无更改",
        "ja-JP": "変更なし"
    },
    "No package changes are required for this project.": {
        "zh-CN": "此项目无需更改软件包。",
        "ja-JP": "このプロジェクトのパッケージに変更は必要ありません。"
    },
    "The following legacy files and folders will be removed.": {
        "zh-CN": "应用后将移除以下旧文件和文件夹。",
        "ja-JP": "適用すると、次の旧ファイルとフォルダーが削除されます。"
    },
    "No package resolve is required.": {
        "zh-CN": "无需解析软件包依赖。",
        "ja-JP": "パッケージの依存関係の解決は不要です。"
    },
    "No registered projects available.": {
        "zh-CN": "没有已添加的项目。",
        "ja-JP": "登録済みのプロジェクトはありません。"
    },
    "One argument per line. The daemon validates forbidden arguments.": {
        "zh-CN": "每行填写一个参数。后台服务将检查禁止使用的参数。",
        "ja-JP": "引数は1行に1つ入力してください。使用できない引数はバックグラウンドサービスが検証します。"
    },
    "Only the ALCOMD registry entry is removed. The editor remains installed.": {
        "zh-CN": "仅删除 ALCOMD 中的安装记录，不会卸载编辑器。",
        "ja-JP": "ALCOMDの登録情報のみを削除します。エディターはアンインストールされません。"
    },
    "open": {
        "zh-CN": "已打开",
        "ja-JP": "起動済み"
    },
    "opening": {
        "zh-CN": "正在打开",
        "ja-JP": "起動中"
    },
    "Operation control": {
        "zh-CN": "任务控制",
        "ja-JP": "タスクの操作"
    },
    "Package changes started.": {
        "zh-CN": "已开始应用软件包更改。",
        "ja-JP": "パッケージの変更を開始しました。"
    },
    "Packages already installed in projects stay installed.": {
        "zh-CN": "已安装到项目中的软件包将保留。",
        "ja-JP": "プロジェクトにインストール済みのパッケージは保持されます。"
    },
    "Packages are up to date": {
        "zh-CN": "软件包已是最新版本",
        "ja-JP": "パッケージは最新です"
    },
    "Dependency conflicts": {
        "zh-CN": "依赖冲突",
        "ja-JP": "依存関係の競合"
    },
    "Continuing will leave these installed packages without required dependencies.": {
        "zh-CN": "继续卸载会使以下已安装的软件包缺少必需的依赖。",
        "ja-JP": "続行すると、以下のインストール済みパッケージに必要な依存パッケージが不足します。"
    },
    "{package} requires {dependency} ({range}).": {
        "zh-CN": "{package} 依赖 {dependency}（{range}）。",
        "ja-JP": "{package} には {dependency}（{range}）が必要です。"
    },
    "patch or minor downgrade": {
        "zh-CN": "补丁或次版本降级",
        "ja-JP": "パッチまたはマイナーバージョンのダウングレード"
    },
    "patch or minor upgrade": {
        "zh-CN": "补丁或次版本升级",
        "ja-JP": "パッチまたはマイナーバージョンの更新"
    },
    "Permission": {
        "zh-CN": "权限",
        "ja-JP": "権限"
    },
    "Permission granted.": {
        "zh-CN": "已授予权限。",
        "ja-JP": "権限を付与しました。"
    },
    "Permission revoked.": {
        "zh-CN": "已撤销权限。",
        "ja-JP": "権限を取り消しました。"
    },
    "Plan fingerprint:": {
        "zh-CN": "计划指纹：",
        "ja-JP": "プランのフィンガープリント："
    },
    "Progress is temporarily unavailable. ALCOMD will keep following the same task.": {
        "zh-CN": "暂时无法读取进度。ALCOMD 将继续跟踪此任务。",
        "ja-JP": "現在、進捗を取得できません。ALCOMDは引き続き同じタスクを追跡します。"
    },
    "Project already uses Unity {version}.": {
        "zh-CN": "此项目已使用 Unity {version}。",
        "ja-JP": "このプロジェクトはすでにUnity {version}を使用しています。"
    },
    "Project folder name": {
        "zh-CN": "项目文件夹名称",
        "ja-JP": "プロジェクトフォルダー名"
    },
    "Project registered at revision {revision}.": {
        "zh-CN": "项目已添加，修订号为 {revision}。",
        "ja-JP": "プロジェクトを登録しました（リビジョン {revision}）。"
    },
    "Project root": {
        "zh-CN": "项目路径",
        "ja-JP": "プロジェクトのパス"
    },
    "Project Unity version: {version}": {
        "zh-CN": "项目 Unity 版本：{version}",
        "ja-JP": "プロジェクトのUnityバージョン：{version}"
    },
    "queued": {
        "zh-CN": "排队中",
        "ja-JP": "待機中"
    },
    "Reading progress…": {
        "zh-CN": "正在读取进度…",
        "ja-JP": "進捗を読み込み中…"
    },
    "recovering": {
        "zh-CN": "恢复中",
        "ja-JP": "復旧中"
    },
    "Refresh repository": {
        "zh-CN": "刷新存储库",
        "ja-JP": "リポジトリを更新"
    },
    "Refreshing repository": {
        "zh-CN": "正在刷新存储库",
        "ja-JP": "リポジトリを更新中"
    },
    "Register": {
        "zh-CN": "添加",
        "ja-JP": "登録"
    },
    "Register project": {
        "zh-CN": "添加已有项目",
        "ja-JP": "既存のプロジェクトを追加"
    },
    "Remote URL": {
        "zh-CN": "远程 URL",
        "ja-JP": "リモートURL"
    },
    "Remove {name} from favorites": {
        "zh-CN": "取消收藏 {name}",
        "ja-JP": "{name}をお気に入りから削除"
    },
    "Remove {name} from the list?": {
        "zh-CN": "从列表删除 {name}？",
        "ja-JP": "{name}を一覧から削除しますか？"
    },
    "Remove {name} from your sources?": {
        "zh-CN": "从来源中删除 {name}？",
        "ja-JP": "ソースから{name}を削除しますか？"
    },
    "Remove {name} from your templates?": {
        "zh-CN": "从模板中删除 {name}？",
        "ja-JP": "テンプレートから{name}を削除しますか？"
    },
    "Remove favorite": {
        "zh-CN": "取消收藏",
        "ja-JP": "お気に入りから削除"
    },
    "Remove installation": {
        "zh-CN": "删除安装记录",
        "ja-JP": "登録を削除"
    },
    "Remove repository": {
        "zh-CN": "删除存储库",
        "ja-JP": "リポジトリを削除"
    },
    "Remove template": {
        "zh-CN": "删除模板",
        "ja-JP": "テンプレートを削除"
    },
    "Remove this repository?": {
        "zh-CN": "删除此存储库？",
        "ja-JP": "このリポジトリを削除しますか？"
    },
    "Remove Unity installation": {
        "zh-CN": "删除 Unity 安装记录",
        "ja-JP": "Unityの登録を削除"
    },
    "Repository added.": {
        "zh-CN": "已添加存储库。",
        "ja-JP": "リポジトリを追加しました。"
    },
    "Repository refreshed.": {
        "zh-CN": "已刷新存储库。",
        "ja-JP": "リポジトリを更新しました。"
    },
    "Repository removed.": {
        "zh-CN": "已删除存储库。",
        "ja-JP": "リポジトリを削除しました。"
    },
    "Repository URL": {
        "zh-CN": "存储库 URL",
        "ja-JP": "リポジトリのURL"
    },
    "Request cancellation?": {
        "zh-CN": "请求取消？",
        "ja-JP": "キャンセルを要求しますか？"
    },
    "Resource ID": {
        "zh-CN": "资源 ID",
        "ja-JP": "リソースID"
    },
    "Resource kind": {
        "zh-CN": "资源类型",
        "ja-JP": "リソースの種類"
    },
    "retain data": {
        "zh-CN": "保留数据",
        "ja-JP": "データを保持"
    },
    "Review": {
        "zh-CN": "确认",
        "ja-JP": "確認"
    },
    "Review backup restore": {
        "zh-CN": "确认恢复备份",
        "ja-JP": "バックアップの復元内容を確認"
    },
    "Review extension install": {
        "zh-CN": "确认扩展安装",
        "ja-JP": "拡張機能のインストールを確認"
    },
    "Review extension uninstall": {
        "zh-CN": "确认扩展卸载",
        "ja-JP": "拡張機能のアンインストールを確認"
    },
    "Review import": {
        "zh-CN": "确认导入",
        "ja-JP": "インポート内容を確認"
    },
    "Review migration": {
        "zh-CN": "确认迁移",
        "ja-JP": "移行内容を確認"
    },
    "Review project creation": {
        "zh-CN": "确认创建项目",
        "ja-JP": "プロジェクトの作成を確認"
    },
    "Review registration": {
        "zh-CN": "确认添加",
        "ja-JP": "登録内容を確認"
    },
    "Review removal": {
        "zh-CN": "确认删除",
        "ja-JP": "削除内容を確認"
    },
    "Review repository": {
        "zh-CN": "确认存储库",
        "ja-JP": "リポジトリを確認"
    },
    "Review the changes ALCOMD will make to this project.": {
        "zh-CN": "请确认 ALCOMD 将对此项目进行的更改。",
        "ja-JP": "ALCOMDがこのプロジェクトに適用する変更を確認してください。"
    },
    "Review the removal before applying it.": {
        "zh-CN": "请在应用前确认删除内容。",
        "ja-JP": "適用前に削除内容を確認してください。"
    },
    "Review Unity migration": {
        "zh-CN": "确认 Unity 迁移",
        "ja-JP": "Unityの移行内容を確認"
    },
    "Revoke": {
        "zh-CN": "撤销",
        "ja-JP": "取り消し"
    },
    "same version": {
        "zh-CN": "相同版本",
        "ja-JP": "同じバージョン"
    },
    "Save launch arguments": {
        "zh-CN": "保存启动参数",
        "ja-JP": "起動引数を保存"
    },
    "Select an installation": {
        "zh-CN": "选择安装",
        "ja-JP": "インストールを選択"
    },
    "Source type": {
        "zh-CN": "来源类型",
        "ja-JP": "ソースの種類"
    },
    "Specify the exact permission and resource scope. Changes take effect only after Grant or Revoke.": {
        "zh-CN": "请填写准确的权限名称和资源范围。仅在点击授予或撤销后生效。",
        "ja-JP": "正確な権限とリソース範囲を指定してください。「付与」または「取り消し」を実行した後に変更が有効になります。"
    },
    "Store": {
        "zh-CN": "不压缩",
        "ja-JP": "無圧縮"
    },
    "succeeded": {
        "zh-CN": "已完成",
        "ja-JP": "完了"
    },
    "Supported": {
        "zh-CN": "支持",
        "ja-JP": "対応"
    },
    "Target must be absent": {
        "zh-CN": "目标必须不存在",
        "ja-JP": "作成先が存在しないこと"
    },
    "Target parent": {
        "zh-CN": "目标父目录",
        "ja-JP": "作成先の親フォルダー"
    },
    "Target Unity installation": {
        "zh-CN": "目标 Unity 安装",
        "ja-JP": "移行先のUnity"
    },
    "Target Unity version": {
        "zh-CN": "目标 Unity 版本",
        "ja-JP": "移行先のUnityバージョン"
    },
    "The connected daemon did not negotiate {capability}.": {
        "zh-CN": "当前连接的后台服务不支持 {capability}。",
        "ja-JP": "接続中のバックグラウンドサービスは{capability}に対応していません。"
    },
    "The daemon validates and owns this path.": {
        "zh-CN": "此路径由后台服务验证和管理。",
        "ja-JP": "このパスはバックグラウンドサービスが検証・管理します。"
    },
    "The daemon will revalidate this frozen plan before applying it.": {
        "zh-CN": "应用前，后台服务将重新验证此已冻结的计划。",
        "ja-JP": "適用前に、バックグラウンドサービスが確定済みのプランを再検証します。"
    },
    "The daemon will revalidate this frozen plan before importing.": {
        "zh-CN": "导入前，后台服务将重新验证此已冻结的计划。",
        "ja-JP": "インポート前に、バックグラウンドサービスが確定済みのプランを再検証します。"
    },
    "The daemon will revalidate this frozen plan. A stale plan fails instead of being silently replaced.": {
        "zh-CN": "后台服务将重新验证此已冻结的计划。过期计划会失败，不会被静默替换。",
        "ja-JP": "バックグラウンドサービスが確定済みのプランを再検証します。古いプランは自動で置き換えず、エラーになります。"
    },
    "The daemon will revalidate this install plan before applying it.": {
        "zh-CN": "应用前，后台服务将重新验证此安装计划。",
        "ja-JP": "適用前に、バックグラウンドサービスがインストールプランを再検証します。"
    },
    "The daemon will revalidate this uninstall plan before applying it.": {
        "zh-CN": "应用前，后台服务将重新验证此卸载计划。",
        "ja-JP": "適用前に、バックグラウンドサービスがアンインストールプランを再検証します。"
    },
    "The package information changed or is no longer available. Refresh the package list and try again.": {
        "zh-CN": "软件包信息发生变化或已不可用。请刷新软件包列表后重试。",
        "ja-JP": "パッケージ情報が変更されたか、利用できなくなりました。パッケージ一覧を更新して再試行してください。"
    },
    "The selected package actions conflict. Review the selection and try again.": {
        "zh-CN": "所选软件包操作存在冲突。请检查选择后重试。",
        "ja-JP": "選択したパッケージの操作が競合しています。選択内容を確認して再試行してください。"
    },
    "The Unity migration did not complete.": {
        "zh-CN": "Unity 迁移未完成。",
        "ja-JP": "Unityの移行が完了しませんでした。"
    },
    "This package is not currently installed in the project.": {
        "zh-CN": "项目中尚未安装此软件包。",
        "ja-JP": "このパッケージはプロジェクトにインストールされていません。"
    },
    "This project changed while the package changes were being prepared. Refresh the package list and try again.": {
        "zh-CN": "准备软件包更改时项目发生了变化。请刷新软件包列表后重试。",
        "ja-JP": "パッケージの変更を準備中にプロジェクトが変更されました。パッケージ一覧を更新して再試行してください。"
    },
    "This project requires Unity {version}. No exact matching Unity installation was found.": {
        "zh-CN": "此项目需要 Unity {version}，未找到版本完全匹配的 Unity 安装。",
        "ja-JP": "このプロジェクトにはUnity {version}が必要ですが、完全に一致するバージョンが見つかりません。"
    },
    "This removes only the ALCOMD registry entry. It does not delete the Unity project.": {
        "zh-CN": "仅删除 ALCOMD 中的项目记录，不会删除 Unity 项目文件。",
        "ja-JP": "ALCOMDの登録情報のみを削除します。Unityプロジェクトのファイルは削除しません。"
    },
    "this repository": {
        "zh-CN": "此存储库",
        "ja-JP": "このリポジトリ"
    },
    "This repository has {count} reported issues.": {
        "zh-CN": "此存储库报告了 {count} 个问题。",
        "ja-JP": "このリポジトリには {count} 件の問題があります。"
    },
    "To": {
        "zh-CN": "到",
        "ja-JP": "変更後"
    },
    "Unable to open Unity: {code}": {
        "zh-CN": "无法打开 Unity：{code}",
        "ja-JP": "Unityを開けません：{code}"
    },
    "Uninstall extension": {
        "zh-CN": "卸载扩展",
        "ja-JP": "拡張機能をアンインストール"
    },
    "Unity {version} is required. No exact matching Unity installation was found.": {
        "zh-CN": "需要 Unity {version}，未找到版本完全匹配的 Unity 安装。",
        "ja-JP": "Unity {version}が必要ですが、完全に一致するバージョンが見つかりません。"
    },
    "Unity action failed: {code}": {
        "zh-CN": "Unity 操作失败：{code}",
        "ja-JP": "Unityの操作に失敗しました：{code}"
    },
    "Unity actions": {
        "zh-CN": "Unity 操作",
        "ja-JP": "Unityの操作"
    },
    "Unity executable": {
        "zh-CN": "Unity 可执行文件",
        "ja-JP": "Unityの実行ファイル"
    },
    "Unity installation for this launch": {
        "zh-CN": "本次启动使用的 Unity",
        "ja-JP": "今回の起動に使用するUnity"
    },
    "Unity installation registered.": {
        "zh-CN": "已添加 Unity。",
        "ja-JP": "Unityを登録しました。"
    },
    "Unity installation removed from the list.": {
        "zh-CN": "已从列表删除 Unity。",
        "ja-JP": "Unityを一覧から削除しました。"
    },
    "Unity installation required": {
        "zh-CN": "需要安装 Unity",
        "ja-JP": "Unityのインストールが必要です"
    },
    "Unity Editor version could not be verified.": {
        "zh-CN": "无法验证 Unity Editor 版本。",
        "ja-JP": "Unity Editor のバージョンを確認できませんでした。"
    },
    "Unity installation could not be validated.": {
        "zh-CN": "无法验证 Unity 安装。",
        "ja-JP": "Unity のインストールを検証できませんでした。"
    },
    "Unity installations refreshed.": {
        "zh-CN": "已刷新 Unity 安装列表。",
        "ja-JP": "Unityのインストール一覧を更新しました。"
    },
    "Unity launch {state}.": {
        "zh-CN": "Unity 启动状态：{state}。",
        "ja-JP": "Unityの起動状態：{state}。"
    },
    "Unity launch arguments": {
        "zh-CN": "Unity 启动参数",
        "ja-JP": "Unityの起動引数"
    },
    "Unity launch arguments cleared.": {
        "zh-CN": "已清除 Unity 启动参数。",
        "ja-JP": "Unityの起動引数を消去しました。"
    },
    "Unity launch arguments updated.": {
        "zh-CN": "已更新 Unity 启动参数。",
        "ja-JP": "Unityの起動引数を更新しました。"
    },
    "Unity migration accepted.": {
        "zh-CN": "已接受 Unity 迁移请求。",
        "ja-JP": "Unityの移行リクエストを受け付けました。"
    },
    "Unnamed repository": {
        "zh-CN": "未命名存储库",
        "ja-JP": "名前のないリポジトリ"
    },
    "Unregister": {
        "zh-CN": "从列表删除",
        "ja-JP": "一覧から削除"
    },
    "Unregister this project?": {
        "zh-CN": "从列表删除此项目？",
        "ja-JP": "このプロジェクトを一覧から削除しますか？"
    },
    "Version {version}": {
        "zh-CN": "版本 {version}",
        "ja-JP": "バージョン {version}"
    },
    "View template": {
        "zh-CN": "查看模板",
        "ja-JP": "テンプレートを表示"
    },
    "VPM packages require a separate resolve after restoration.": {
        "zh-CN": "恢复后需要单独解析 VPM 软件包依赖。",
        "ja-JP": "復元後にVPMパッケージの依存関係を別途解決する必要があります。"
    },
    "Other permissions": { "zh-CN": "其他权限", "ja-JP": "その他の権限" },
    "Extension terms": { "zh-CN": "扩展使用条款", "ja-JP": "拡張機能の利用条件" },
    "Decline": { "zh-CN": "拒绝", "ja-JP": "拒否" },
    "Agree and continue": { "zh-CN": "同意并继续", "ja-JP": "同意して次へ" },
    "Agree and install": { "zh-CN": "同意并安装", "ja-JP": "同意してインストール" },
    "Installation not completed: the terms were declined.": { "zh-CN": "安装未完成：已拒绝使用条款。", "ja-JP": "利用条件が拒否されたため、インストールは完了していません。" },
    "Installation not completed: the required permissions were declined.": { "zh-CN": "安装未完成：已拒绝必需权限。", "ja-JP": "必須の権限が拒否されたため、インストールは完了していません。" },
    "You cannot approve extension permissions with this connection.": { "zh-CN": "当前连接无权批准扩展权限。", "ja-JP": "この接続では拡張機能の権限を承認できません。" },
};
