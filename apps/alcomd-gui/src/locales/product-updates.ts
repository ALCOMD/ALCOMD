import type { TranslationTable } from "../i18n-types";

export const productUpdateMessages: TranslationTable = {
    "Check for updates here. Windows Installer will upgrade this MSI in its current installation scope.": {
        "zh-CN": "可在此检查更新。Windows Installer 会按原安装范围升级 MSI 版。",
        "ja-JP": "ここで更新を確認できます。Windows Installer が現在のインストール範囲のまま MSI 版を更新します。",
    },
    "Check for updates here. After you confirm, the system will ask for administrator approval to install the verified DEB with APT.": {
        "zh-CN": "可在此检查更新。确认安装后，系统会请求管理员授权，由 APT 安装已验签的 DEB 包。",
        "ja-JP": "ここで更新を確認できます。インストールを確定すると管理者認証が求められ、APT が署名検証済みの DEB をインストールします。",
    },
    "Open the official website": { "zh-CN": "打开官网", "ja-JP": "公式サイトを開く" },
    "Sparkle checks for updates and guides you through installation.": {
        "zh-CN": "Sparkle 会检查更新并引导你完成安装。",
        "ja-JP": "Sparkle が更新を確認し、インストール手順をご案内します。",
    },
    "Sparkle could not start a check. Try again later or download the latest DMG.": {
        "zh-CN": "Sparkle 暂时无法检查更新。请稍后重试，或从官网下载新版 DMG。",
        "ja-JP": "Sparkle で更新を確認できません。後でもう一度試すか、最新の DMG をダウンロードしてください。",
    },
    "Could not open the website. Check your default browser and try again.": {
        "zh-CN": "无法打开官网。请检查默认浏览器并重试。",
        "ja-JP": "公式サイトを開けません。既定のブラウザーを確認し、もう一度お試しください。",
    },
    "Could not read the update status. Reconnect to Core and refresh the status.": {
        "zh-CN": "无法读取更新状态。请重新连接核心服务并刷新状态。",
        "ja-JP": "更新状況を取得できませんでした。コアに再接続して状況を更新してください。",
    },
    "The update request was not confirmed. Refresh the status before trying again.": {
        "zh-CN": "未能确认更新请求的结果。请先刷新状态，再决定是否重试。",
        "ja-JP": "更新リクエストの結果を確認できませんでした。再試行する前に更新状況を確認してください。",
    },
    "Refresh update status": { "zh-CN": "刷新更新状态", "ja-JP": "更新状況を再取得" },
    "Could not open Microsoft Store. Open its Library to check for updates.": {
        "zh-CN": "无法打开 Microsoft Store。请在商店的“库”中检查更新。",
        "ja-JP": "Microsoft Store を開けませんでした。ストアのライブラリで更新を確認してください。",
    },
    "Preparing installation…": { "zh-CN": "正在准备安装…", "ja-JP": "インストールを準備中…" },
    "Command-line integration": { "zh-CN": "命令行集成", "ja-JP": "コマンドライン連携" },
    "Enable CLI command": { "zh-CN": "启用 CLI 命令", "ja-JP": "CLI コマンドを有効にする" },
    "Repair CLI command": { "zh-CN": "修复 CLI 命令", "ja-JP": "CLI コマンドを修復する" },
    "Remove CLI command": { "zh-CN": "移除 CLI 命令", "ja-JP": "CLI コマンドを削除する" },
    "Enable the alcomd command for this account.": { "zh-CN": "为当前账号启用 alcomd 命令。", "ja-JP": "このアカウントで alcomd コマンドを有効にできます。" },
    "The alcomd command is available in ~/.local/bin.": { "zh-CN": "alcomd 命令已安装在 ~/.local/bin。", "ja-JP": "alcomd コマンドは ~/.local/bin にあります。" },
    "The command needs repair. If the AppImage moved, reopen it from its current location.": {
        "zh-CN": "命令需要修复。如果 AppImage 已移动，请从当前位置重新打开它。",
        "ja-JP": "コマンドの修復が必要です。AppImage を移動した場合は、現在の場所から開き直してください。",
    },
    "An existing file conflicts with CLI integration. ALCOMD preserved it.": {
        "zh-CN": "现有文件与命令行集成冲突。ALCOMD 已保留该文件。",
        "ja-JP": "既存のファイルがコマンドライン連携と競合しています。ALCOMD はそのファイルを保持しました。",
    },
    "Updating CLI integration…": { "zh-CN": "正在更新命令行集成…", "ja-JP": "コマンドライン連携を更新しています…" },
    "CLI integration could not be changed. Reopen the AppImage and retry.": {
        "zh-CN": "无法更改命令行集成。请重新打开 AppImage 后重试。",
        "ja-JP": "コマンドライン連携を変更できませんでした。AppImage を開き直して再試行してください。",
    },
    "Product updates": { "zh-CN": "产品更新", "ja-JP": "製品の更新" },
    "Update download source": { "zh-CN": "更新下载源", "ja-JP": "更新のダウンロード元" },
    "Official source only": { "zh-CN": "仅使用官方源", "ja-JP": "公式配布元のみ" },
    "Prefer official source": { "zh-CN": "优先使用官方源", "ja-JP": "公式配布元を優先" },
    "Prefer Gitee mirror": { "zh-CN": "优先使用 Gitee 镜像", "ja-JP": "Gitee ミラーを優先" },
    "Version {version} is available.": { "zh-CN": "版本 {version} 可供下载。", "ja-JP": "バージョン {version} をダウンロードできます。" },
    "Check for updates": { "zh-CN": "检查更新", "ja-JP": "更新を確認" },
    "Checking for updates…": { "zh-CN": "正在检查更新…", "ja-JP": "更新を確認しています…" },
    "You are using the latest version.": { "zh-CN": "当前已是最新版本。", "ja-JP": "最新バージョンを使用しています。" },
    "Version {version} is available ({size} MiB).": { "zh-CN": "版本 {version} 可供下载（{size} MiB）。", "ja-JP": "バージョン {version}（{size} MiB）をダウンロードできます。" },
    "Download update": { "zh-CN": "下载更新", "ja-JP": "更新をダウンロード" },
    "Downloading the signed update…": { "zh-CN": "正在下载已签名的更新…", "ja-JP": "署名済みの更新をダウンロードしています…" },
    "Version {version} is ready to install.": { "zh-CN": "版本 {version} 已准备好安装。", "ja-JP": "バージョン {version} をインストールできます。" },
    "Install and restart": { "zh-CN": "安装并重启", "ja-JP": "インストールして再起動" },
    "Open installer": { "zh-CN": "打开安装程序", "ja-JP": "セットアップを開く" },
    "ALCOMD will close to complete the update. Close any other ALCOMD clients before continuing.": {
        "zh-CN": "ALCOMD 将退出以完成更新。请先关闭其他 ALCOMD 客户端。",
        "ja-JP": "更新を完了するため ALCOMD を終了します。続行する前に、ほかの ALCOMD クライアントを閉じてください。",
    },
    "The update could not be prepared. Check again to retry.": { "zh-CN": "更新准备失败。请重新检查后重试。", "ja-JP": "更新を準備できませんでした。もう一度更新を確認してください。" },
    "The update could not finish. Close other ALCOMD clients and check again. If prompted, authorize the installation.": {
        "zh-CN": "更新未完成。请关闭其他 ALCOMD 客户端后重新检查更新。如系统请求授权，请确认安装。",
        "ja-JP": "更新を完了できませんでした。ほかの ALCOMD クライアントを閉じて、もう一度更新を確認してください。認証を求められた場合はインストールを許可してください。",
    },
    "Continue or cancel in the ALCOMD installer.": { "zh-CN": "请在 ALCOMD 安装程序中继续或取消。", "ja-JP": "ALCOMD セットアップで続行するか、キャンセルしてください。" },
    "Open Microsoft Store updates": { "zh-CN": "打开 Microsoft Store 更新页", "ja-JP": "Microsoft Store の更新を開く" },
    "Microsoft Store manages updates for this installation.": { "zh-CN": "此安装由 Microsoft Store 管理更新。", "ja-JP": "このインストールの更新は Microsoft Store が管理します。" },
    "Restarting to complete the update…": { "zh-CN": "正在重启以完成更新…", "ja-JP": "更新を完了するため再起動しています…" },
};
