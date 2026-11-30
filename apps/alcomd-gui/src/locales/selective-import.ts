import type { TranslationTable } from "../i18n-types";

export const selectiveImportMessages: TranslationTable = {
    "Import existing data": { "zh-CN": "导入现有资料", "ja-JP": "既存のデータをインポート" },
    "Choose an existing data folder. Imported records are added to v4; the source application and its data stay in place.": {
        "zh-CN": "选择现有资料目录。导入只向 v4 添加记录，来源应用和资料保持原样。",
        "ja-JP": "既存のデータフォルダーを選択してください。データは v4 に追加され、元のアプリとデータは保持されます。",
    },
    "Choose source data folder": { "zh-CN": "选择来源资料目录", "ja-JP": "元データのフォルダーを選択" },
    "Source application": { "zh-CN": "来源应用", "ja-JP": "元のアプリ" },
    "Import category": { "zh-CN": "导入类别", "ja-JP": "インポートの種類" },
    "Repositories and local packages": { "zh-CN": "仓库和本地包", "ja-JP": "リポジトリとローカルパッケージ" },
    "Favorite projects": { "zh-CN": "收藏项目", "ja-JP": "お気に入りのプロジェクト" },
    "Projects with launch arguments": { "zh-CN": "包含启动参数的项目", "ja-JP": "起動引数のあるプロジェクト" },
    "Local packages": { "zh-CN": "本地包", "ja-JP": "ローカルパッケージ" },
    "Template archives": { "zh-CN": "模板归档", "ja-JP": "テンプレートアーカイブ" },
    "Templates needing review": { "zh-CN": "需单独处理的模板", "ja-JP": "個別の確認が必要なテンプレート" },
    "Preview import": { "zh-CN": "预览导入", "ja-JP": "インポートをプレビュー" },
    "Review the selected source before importing. Duplicates are skipped and v4 records are preserved.": {
        "zh-CN": "确认来源内容后再导入。重复项会跳过，现有 v4 记录会保留。",
        "ja-JP": "インポート前に内容を確認してください。重複はスキップされ、既存の v4 データは保持されます。",
    },
    "Import selected category": { "zh-CN": "导入所选类别", "ja-JP": "選択した種類をインポート" },
    "Import completed. Existing v4 records were preserved.": { "zh-CN": "导入完成，原有 v4 记录已保留。", "ja-JP": "インポートが完了しました。既存の v4 データは保持されました。" },
    "Import could not complete. Check the source data, then preview again.": {
        "zh-CN": "导入未完成。请检查来源资料，然后重新预览。",
        "ja-JP": "インポートを完了できませんでした。元データを確認し、再度プレビューしてください。",
    },
    "The installed importer could not be verified.": { "zh-CN": "无法验证内置导入器。", "ja-JP": "組み込みのインポーターを検証できませんでした。" },
    "The import took too long. Check the source and preview again.": { "zh-CN": "导入超时。请检查来源后重新预览。", "ja-JP": "インポートがタイムアウトしました。元データを確認して再度プレビューしてください。" },
};
