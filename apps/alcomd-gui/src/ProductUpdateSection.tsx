import { invoke, isTauri } from "@tauri-apps/api/core";
import { useCallback, useEffect, useId, useRef, useState } from "react";

import { useTranslation } from "./i18n";
import type { ProductUpdateStatus as UpdateStatus } from "@alcomd/sdk";
import type { Translate } from "./i18n-types";
import { Button, Dialog, DialogCloseButton } from "./Material";

type Action = "status" | "check" | "download" | "cancel" | "install" | "openStore" | "openDownloads" | "checkMacos";
type ActionArgs =
    | [action: "install" | "download", version: string]
    | [action: Exclude<Action, "install" | "download">, version?: undefined, manual?: boolean];

async function productUpdate(action: Action, version?: string): Promise<UpdateStatus> {
    if (!isTauri()) return { state: "unsupported" };
    if (action === "openStore") {
        await invoke("gui_open_store_updates");
        return { state: "microsoftStore" };
    }
    if (action === "openDownloads") return invoke("gui_product_update_open_downloads");
    if (action === "checkMacos") return invoke("gui_product_update_check");
    if (action === "install") return invoke("gui_product_update_install", { params: { version, confirm: true } });
    if (action === "download") return invoke("gui_product_update_download", { params: { version } });
    return invoke(`gui_product_update_${action}`);
}

async function readInstallationStatus(): Promise<UpdateStatus> {
    for (let attempt = 1; ; attempt++) {
        await new Promise(resolve => window.setTimeout(resolve, 500));
        try {
            return await productUpdate("status");
        } catch (error) {
            if (attempt >= 3) throw error;
        }
    }
}

// The native status call releases the GUI's connections on Linux update restart.
// Keep observing a confirmed handoff after navigation, without replaying the write.
async function installAndObserve(version: string, preparing: (status: UpdateStatus) => void): Promise<UpdateStatus> {
    let result: UpdateStatus;
    try {
        result = await productUpdate("install", version);
    } catch (error) {
        result = await readInstallationStatus();
        if (!["installing", "installerOpen", "restarting", "installFailed", "failed"].includes(result.state)) throw error;
    }
    if (result.state === "installing") {
        preparing(result);
        do {
            result = await readInstallationStatus();
        } while (result.state === "installing");
    }
    return result;
}

export function ProductUpdateSection() {
    const { locale, t } = useTranslation();
    const titleId = useId();
    const [status, setStatus] = useState<UpdateStatus>({ state: "unsupported" });
    const [issue, setIssue] = useState<"openStore" | "openDownloads" | "checkMacos" | "status" | "unconfirmed">();
    const [pending, setPending] = useState(false);
    const [confirmedVersion, setConfirmedVersion] = useState<string>();
    const sequence = useRef(0);
    const acting = useRef(false);
    const update = useCallback(async (...args: ActionArgs) => {
        const [action, version, manual = action !== "status"] = args;
        if (acting.current) return;
        const id = ++sequence.current;
        if (manual) {
            acting.current = true;
            setPending(true);
        }
        try {
            const result = action === "install"
                ? await installAndObserve(version, status => {
                    if (id !== sequence.current) return;
                    setStatus(status);
                    setConfirmedVersion(undefined);
                })
                : await productUpdate(action, version);
            if (id === sequence.current) {
                setIssue(undefined);
                setStatus(result);
                setConfirmedVersion(previous => result.state === "ready" && previous === result.version ? previous : undefined);
            }
        } catch {
            if (id === sequence.current) {
                setConfirmedVersion(undefined);
                // Losing an RPC reply does not mean the Core stopped the update.
                setIssue(previous => action === "openStore" || action === "openDownloads" || action === "checkMacos" ? action
                    : action === "status" && previous !== "unconfirmed" ? "status" : "unconfirmed");
            }
        } finally {
            if (manual) {
                acting.current = false;
                if (id === sequence.current) setPending(false);
            }
        }
    }, []);

    useEffect(() => {
        void update("status");
        return () => { sequence.current++; };
    }, [update]);

    const transfer = status.state === "checking" || status.state === "downloading";
    // Updates may also be started by CLI, MCP or another GUI.
    const refreshDelay = issue === "status" || issue === "unconfirmed" ? 5000
        : transfer || status.state === "installing" || status.state === "installerOpen" ? 500
        : ["unsupported", "microsoftStore", "macosBundle", "restarting"].includes(status.state) ? 0 : 5000;
    useEffect(() => {
        if (!refreshDelay) return;
        let active = true;
        let timer: number;
        const refresh = async () => {
            await update("status");
            if (active) timer = window.setTimeout(() => void refresh(), refreshDelay);
        };
        timer = window.setTimeout(() => void refresh(), refreshDelay);
        return () => {
            active = false;
            window.clearTimeout(timer);
        };
    }, [refreshDelay, update]);

    if (issue === "status" || issue === "unconfirmed") return <section className="notice-card" aria-labelledby={titleId}>
        <h2 id={titleId}>{t("Product updates")}</h2>
        <p role="alert">{issue === "status"
            ? t("Could not read the update status. Reconnect to Core and refresh the status.")
            : t("The update request was not confirmed. Refresh the status before trying again.")}</p>
        <Button type="button" disabled={pending} onClick={() => void update("status", undefined, true)}>{t("Refresh update status")}</Button>
    </section>;
    if (status.state === "unsupported") return null;
    const restart = t("Install and restart");

    return <section className="notice-card" aria-labelledby={titleId}>
        <h2 id={titleId}>{t("Product updates")}</h2>
        <p role="status">{updateMessage(status, t, locale)}</p>
        {issue === "openStore" && <p role="alert">{t("Could not open Microsoft Store. Open its Library to check for updates.")}</p>}
        {issue === "checkMacos" && <p role="alert">{t("Sparkle could not start a check. Try again later or download the latest DMG.")}</p>}
        {issue === "openDownloads" && <p role="alert">{t("Could not open the website. Check your default browser and try again.")}</p>}
        {status.state === "microsoftStore" &&
            <Button type="button" disabled={pending} onClick={() => void update("openStore")}>{t("Open Microsoft Store updates")}</Button>}
        {status.state === "macosBundle" && <div className="action-row">
            <Button type="button" disabled={pending} onClick={() => void update("checkMacos")}>{t("Check for updates")}</Button>
            {issue && <Button type="button" variant="text" disabled={pending} onClick={() => void update("openDownloads")}>{t("Open the official website")}</Button>}
        </div>}
        {transfer && <Button type="button" disabled={pending} onClick={() => void update("cancel")}>{t("Cancel")}</Button>}
        {(status.state === "idle" || status.state === "windowsInstaller" || status.state === "debianPackage" || status.state === "current" || status.state === "failed" || status.state === "installFailed") &&
            <Button type="button" disabled={pending} onClick={() => void update("check")}>{t("Check for updates")}</Button>}
        {status.state === "available" &&
            <Button type="button" disabled={pending} onClick={() => void update("download", status.version)}>{t("Download update")}</Button>}
        {status.state === "ready" && (status.installer
            ? <Button type="button" disabled={pending} onClick={() => void update("install", status.version)}>{t("Open installer")}</Button>
            : <Button type="button" disabled={pending} onClick={() => setConfirmedVersion(status.version)}>{restart}</Button>)}
        {confirmedVersion && status.state === "ready" && status.version === confirmedVersion && <Dialog open title={restart} onClose={() => setConfirmedVersion(undefined)} actions={<>
            <DialogCloseButton variant="text">{t("Cancel")}</DialogCloseButton>
            <DialogCloseButton afterClose={() => {
                setConfirmedVersion(undefined);
                void update("install", confirmedVersion);
            }}>{restart}</DialogCloseButton>
        </>}>
            <p>{t("ALCOMD will close to complete the update. Close any other ALCOMD clients before continuing.")}</p>
        </Dialog>}
    </section>;
}

function updateMessage(status: UpdateStatus, t: Translate, locale: string): string {
    switch (status.state) {
        case "checking": return t("Checking for updates…");
        case "current": return t("You are using the latest version.");
        case "available": return status.bytes === undefined
            ? t("Version {version} is available.", { version: status.version })
            : t("Version {version} is available ({size} MiB).", {
            version: status.version,
            size: new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(status.bytes / 1048576),
        });
        case "downloading": return t("Downloading the signed update…");
        case "ready": return t("Version {version} is ready to install.", { version: status.version });
        case "failed": return t("The update could not be prepared. Check again to retry.");
        case "installFailed": return t("The update could not finish. Close other ALCOMD clients and check again. If prompted, authorize the installation.");
        case "installerOpen": return t("Continue or cancel in the ALCOMD installer.");
        case "microsoftStore": return t("Microsoft Store manages updates for this installation.");
        case "windowsInstaller": return t("Check for updates here. Windows Installer will upgrade this MSI in its current installation scope.");
        case "debianPackage": return t("Check for updates here. After you confirm, the system will ask for administrator approval to install the verified DEB with APT.");
        case "macosBundle": return t("Sparkle checks for updates and guides you through installation.");
        case "installing": return t("Preparing installation…");
        case "restarting": return t("Restarting to complete the update…");
        default: return "";
    }
}
