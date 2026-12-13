[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[CustomMessages]
InstallConflict=Uninstall the conflicting ALCOMD 4.x installation in Windows Settings > Apps > Installed apps, keep your application data, then run this installer again.
japanese.InstallConflict=Windows の「設定」→「アプリ」→「インストールされているアプリ」で、競合している ALCOMD 4.x をアンインストールしてください。アプリデータを残してから、このセットアップを再実行してください。
chinesesimplified.InstallConflict=请在 Windows「设置 → 应用 → 已安装的应用」中卸载发生冲突的 ALCOMD 4.x，保留应用资料，然后重新运行安装程序。
InstallInventoryUnavailable=Setup could not check the ALCOMD installation records. If ALCOMD 4.x is listed in Installed apps, uninstall it and keep your data, then run this installer again. If no 4.x installation is listed, run Setup with /LOG and save the log for troubleshooting.
japanese.InstallInventoryUnavailable=ALCOMD のインストール情報を確認できませんでした。ALCOMD 4.x が一覧にある場合は、アプリデータを残してアンインストールし、セットアップを再実行してください。表示されない場合は、/LOG を付けてセットアップを実行し、ログを保存してください。
chinesesimplified.InstallInventoryUnavailable=安装程序无法核验 ALCOMD 安装登记。如果「已安装的应用」中有 ALCOMD 4.x，请卸载 4.x、保留应用资料，再重新运行安装程序。如果没有，请用 /LOG 重新运行安装程序并保存日志以便排查。
NonEmptyInstallRootNotice=%1 already contains files. Setup will use this folder.
japanese.NonEmptyInstallRootNotice=%1 には既にファイルがあります。このフォルダーを使ってインストールします。
chinesesimplified.NonEmptyInstallRootNotice=%1 中已有文件。安装程序将使用此目录。
InstallCloseProgramsNotice=Choose Next to close running ALCOMD programs and continue.
japanese.InstallCloseProgramsNotice=「次へ」を選ぶと、実行中の ALCOMD プログラムを終了します。
chinesesimplified.InstallCloseProgramsNotice=点击「下一步」关闭正在运行的 ALCOMD 程序并继续。
InstallProgramsStillRunning=ALCOMD is still waiting for the programs below. Let their work finish, then choose Next to retry, or Cancel to leave the installation unchanged.
PendingExtension=Extension backend
japanese.PendingExtension=拡張機能のバックエンド
chinesesimplified.PendingExtension=扩展后台进程
japanese.InstallProgramsStillRunning=下記の ALCOMD プログラムの終了を待っています。処理が終わったら「次へ」で再試行するか、「キャンセル」で中止してください。
chinesesimplified.InstallProgramsStillRunning=仍在等待下列 ALCOMD 程序。等任务完成后点「下一步」重试，或点「取消」以保持现有安装。
WebView2Required=Microsoft Edge WebView2 Evergreen Runtime (x64) is required. Install it from Microsoft and retry ALCOMD Setup.
japanese.WebView2Required=Microsoft Edge WebView2 Evergreen Runtime (x64) が必要です。Microsoft から入手してインストールし、ALCOMD のセットアップを再実行してください。
chinesesimplified.WebView2Required=需要 Microsoft Edge WebView2 常青运行时（x64）。请从微软下载安装，然后重新运行 ALCOMD 安装程序。
WebView2Download=Open Microsoft's WebView2 download page?
japanese.WebView2Download=Microsoft の WebView2 ダウンロードページを開きますか？
chinesesimplified.WebView2Download=打开微软的 WebView2 下载页面吗？
SiteOpenFailed=The download page could not be opened.
japanese.SiteOpenFailed=ダウンロードページを開けませんでした。
chinesesimplified.SiteOpenFailed=无法打开下载页面。
CliPathInstallFailed=ALCOMD was installed, but its CLI could not be added to PATH.
japanese.CliPathInstallFailed=ALCOMD はインストールされましたが、コマンドラインツールを PATH に追加できませんでした。
chinesesimplified.CliPathInstallFailed=ALCOMD 已安装，但无法将其命令行工具加入 PATH。
CliPathRefresh=Reopen your terminal to use alcomd-cli.
japanese.CliPathRefresh=alcomd-cli を使うには、ターミナルを開き直してください。
chinesesimplified.CliPathRefresh=重新打开终端后即可使用 alcomd-cli。
UninstallDataDescription=This permanently deletes your settings, history, caches, templates, extensions and their data. Export templates you want to keep first. Projects and project backups are kept.
japanese.UninstallDataDescription=設定、履歴、キャッシュ、テンプレート、拡張機能とそのデータを完全に削除します。必要なテンプレートは先にエクスポートしてください。プロジェクトとそのバックアップは保持されます。
chinesesimplified.UninstallDataDescription=将永久删除当前用户的设置、历史记录、缓存、模板、已安装的扩展及其数据。请先导出需要保留的模板。项目和项目备份将予以保留。
CleanupWorkerFailed=Could not verify the cleanup tool. Uninstall was canceled. Repair the installation and try again.
japanese.CleanupWorkerFailed=削除ツールを確認できないため、アンインストールを中止しました。修復してから再試行してください。
chinesesimplified.CleanupWorkerFailed=无法验证数据删除工具，已取消卸载。请修复安装后重试。
DataCleanupFailed=The program was uninstalled, but some local application data could not be removed.
japanese.DataCleanupFailed=アンインストールは完了しましたが、一部のローカルのアプリデータを削除できませんでした。
chinesesimplified.DataCleanupFailed=程序已卸载，但有部分本地应用数据无法删除。
InstallClosingPrograms=Closing ALCOMD programs…
japanese.InstallClosingPrograms=ALCOMD プログラムを終了しています…
chinesesimplified.InstallClosingPrograms=正在关闭 ALCOMD 程序…
UninstallDataTitle=Application data
japanese.UninstallDataTitle=アプリデータ
chinesesimplified.UninstallDataTitle=应用资料
UninstallClearData=Also delete local settings and app data
japanese.UninstallClearData=ローカル設定とアプリデータも削除する
chinesesimplified.UninstallClearData=同时删除本地设置和应用数据
UninstallCloseProgramsTitle=Close running programs
japanese.UninstallCloseProgramsTitle=実行中のプログラムを終了
chinesesimplified.UninstallCloseProgramsTitle=关闭正在运行的程序
UninstallCloseProgramsNotice=Choose Next to close running ALCOMD programs before uninstalling.
japanese.UninstallCloseProgramsNotice=「次へ」を選ぶと、アンインストールの前に実行中の ALCOMD プログラムを終了します。
chinesesimplified.UninstallCloseProgramsNotice=点击「下一步」关闭正在运行的 ALCOMD 程序，然后继续卸载。
KeepInstalledDirectory=Keep the existing installation folder: %1
japanese.KeepInstalledDirectory=現在のインストール先を使ってください：%1
chinesesimplified.KeepInstalledDirectory=请保留当前安装目录：%1
