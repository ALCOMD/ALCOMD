/** Single-extension HTTPS source previews; authorization remains in Core. */
export interface ExtensionInstallationSource { url: string; version: string }
export interface ExtensionLocalization { displayName?: string; description?: string }
export interface ExtensionSourceVersion {
    version: string;
    apiMajor: number;
    displayName: string;
    description?: string;
    localizations?: Record<string, ExtensionLocalization>;
}
export interface ExtensionSourcePreview {
    url: string;
    extensionId: string;
    versions: ExtensionSourceVersion[];
    sourceFingerprint: string;
}
