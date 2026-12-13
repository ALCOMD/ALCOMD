import type { ExtensionRecord, Operation } from "@alcomd/sdk";
import { arrowBackIcon, extensionIcon } from "@alcomd/ui/icons";
import { useCallback, useEffect, useRef, useState } from "react";

import { capabilities, capabilityUnavailableTitle, useCapability } from "./capabilities";
import { ExtensionActions, ExtensionInstallPanel, OperationFollow, useActionScope } from "./CoreActions";
import { ExtensionContributions, runModeLabel } from "./ExtensionReview";
import { supportsPage } from "./extension-pages";
import { useGuiWrite } from "./gui-write-attempt";
import { useTranslation } from "./i18n";
import { localizedDisplayText } from "./localized-display";
import { Icon, MenuItem, Switch } from "./Material";
import { NavigationButton } from "./NavigationButton";
import { navigationLabels } from "./navigation-labels";
import { PagedItems } from "./PagedItems";
import { PageHeader } from "./PageHeader";
import type { GuiRpcClient } from "./rpc";
import { SplitButton } from "./SplitButton";
import { UtilityActionDialog } from "./UtilityActionDialog";
import { UtilityWorkspace } from "./UtilityWorkspace";
import "./ExtensionWorkspace.css";

interface PageProps {
    client: GuiRpcClient;
    navigate(path: string): void;
}

export function ExtensionsPage({ client, navigate }: PageProps) {
    const { t } = useTranslation();
    const writeRequest = useGuiWrite(client);
    const load = useCallback(() => client.extensionsList(), [client]);
    const canManage = useCapability(capabilities.extensionsLifecycle);
    const current = useActionScope(client);
    const pending = useRef(false);
    const [busy, setBusy] = useState(false);
    const [operationId, setOperationId] = useState<string>();
    const [operationTerminal, setOperationTerminal] = useState(false);

    async function toggle(id: string, revision: number, enabled: boolean, refresh: () => void) {
        if (!canManage || pending.current) return;
        pending.current = true;
        setBusy(true);
        try {
            if (enabled) await writeRequest("extensionEnable", id, revision, {});
            else await writeRequest("extensionDisable", id, revision);
            if (!current()) return;
            refresh();
        } catch {
            // GUI writes report failures through the shared action notifications.
        } finally {
            pending.current = false;
            if (current()) setBusy(false);
        }
    }

    return <>
        <UtilityWorkspace changes={["extensions"]} title={t(navigationLabels.extensions)} load={load} tools={() => (
            <ExtensionInstallToolbar client={client} disabled={operationId !== undefined && !operationTerminal}
                onAccepted={(id) => { setOperationId(id); setOperationTerminal(false); }} />
        )}>{(value, refresh) => (
            <section className="extension-workspace extension-library" aria-labelledby="installed-extensions">
                {operationId === undefined ? null : <OperationFollow client={client} key={operationId}
                    onTerminal={() => { setOperationTerminal(true); refresh(); }} operationId={operationId} background />}
                <PagedItems initialItems={value.extensions} initialCursor={value.nextCursor} loadMore={async (cursor) => {
                    const page = await client.extensionsList(cursor);
                    return { items: page.extensions, nextCursor: page.nextCursor };
                }}>{(extensions) => <>
                    <h2 id="installed-extensions">{t("Installed extensions")}</h2>
                    {extensions.length === 0 ? <div className="extension-empty">
                        <span className="extension-emblem"><Icon asset={extensionIcon} /></span>
                        <h3>{t("No extensions installed")}</h3>
                        <p>{t("Install an extension from an online source or a local file.")}</p>
                    </div> : <ul className="extension-list" role="list">
                        {extensions.map((extension) => <li key={extension.extensionId}>
                            <ExtensionListItem extension={extension} navigate={navigate} busy={busy} canManage={canManage}
                                onToggle={(enabled) => void toggle(extension.extensionId, extension.revision, enabled, refresh)} />
                        </li>)}
                    </ul>}
                </>}</PagedItems>
            </section>
        )}</UtilityWorkspace>
    </>;
}

function ExtensionInstallToolbar({ client, disabled, onAccepted }: {
    client: GuiRpcClient;
    disabled: boolean;
    onAccepted(operationId: string): void;
}) {
    const { t } = useTranslation();
    const canManage = useCapability(capabilities.extensionsLifecycle);
    const canReadSource = useCapability(capabilities.extensionsRemoteInstall);
    const [source, setSource] = useState<"online" | "local">();
    const primary = useRef<HTMLElement | null>(null);
    const menu = useRef<HTMLElement | null>(null);
    const previous = useRef<typeof source>(undefined);
    useEffect(() => {
        if (previous.current !== undefined && source === undefined) (previous.current === "online" ? primary : menu).current?.focus();
        previous.current = source;
    }, [source]);
    return <>
        <SplitButton label={t("Install extension")} menuLabel={t("More extension installation options")} primaryRef={primary}
            menuButtonRef={menu} disabled={disabled || !canManage || !canReadSource} onClick={() => setSource("online")}
            title={capabilityUnavailableTitle(canReadSource, capabilities.extensionsRemoteInstall, t)}>
            <MenuItem disabled={disabled || !canManage} label={t("Local file")} onClick={() => setSource("local")} />
        </SplitButton>
        {source === undefined ? null : <UtilityActionDialog wide title={t("Install extension")} onClose={() => setSource(undefined)}>
            <ExtensionInstallPanel client={client} sourceKind={source} onAccepted={onAccepted} />
        </UtilityActionDialog>}
    </>;
}

function ExtensionListItem({ extension, navigate, busy, canManage, onToggle }: {
    extension: ExtensionRecord;
    navigate(path: string): void;
    busy: boolean;
    canManage: boolean;
    onToggle(enabled: boolean): void;
}) {
    const { t, locale } = useTranslation();
    const { extensionId, version, desiredState, quarantineState } = extension;
    const displayName = localizedDisplayText(extension, "displayName", locale) ?? extension.displayName;
    const description = localizedDisplayText(extension, "description", locale);
    const path = `/extensions/${encodeURIComponent(extensionId)}`;

    return <article className="extension-list-item" aria-label={extensionId}>
        <div className="extension-identity-block">
            <span className="extension-emblem"><Icon asset={extensionIcon} /></span>
            <div className="extension-identity-text">
                <h3 lang="">{displayName}</h3>
                <p className="extension-metadata">
                    <span>{t("Version")} {version}</span>
                    <span>{t(runModeLabel(extension))}</span>
                    {displayName === extensionId ? null : <code className="extension-package-id">{extensionId}</code>}
                </p>
                {description === undefined ? null : <p className="extension-description extension-description-preview" lang="">{description}</p>}
            </div>
        </div>
        <div className="extension-list-controls">
            <ExtensionState extension={extension} />
            <div className="extension-list-actions">
                <OpenExtensionButton extension={extension} navigate={navigate} disabled={busy} compact />
                <NavigationButton to={path} onClick={() => navigate(path)} type="button" variant="text">{t("Manage extension")}</NavigationButton>
                <Switch disabled={!canManage || busy || desiredState === "uninstalling" || quarantineState === "quarantined"}
                    label={t("Enabled")} selected={desiredState === "enabled"} onChange={onToggle} />
            </div>
        </div>
    </article>;
}

function ExtensionState({ extension }: { extension: ExtensionRecord }) {
    const { t } = useTranslation();
    const { desiredState, quarantineState, runtimeState } = extension;
    const state = desiredState === "uninstalling" ? "uninstalling"
        : quarantineState === "quarantined" ? "quarantined"
        : runtimeState === "stopped" ? (desiredState === "enabled" ? "enabled" : "disabled")
        : runtimeState;
    const labels = {
        uninstalling: "Uninstalling", quarantined: "Quarantined", disabled: "Disabled", enabled: "Enabled",
        starting: "Starting", running: "Running", stopping: "Stopping", crashed: "Crashed"
    } as const;
    return <span className="extension-state" data-state={state}>{t(labels[state])}</span>;
}

function OpenExtensionButton({ extension, navigate, disabled, compact = false }: {
    extension: ExtensionRecord;
    navigate(path: string): void;
    disabled: boolean;
    compact?: boolean;
}) {
    const { t } = useTranslation();
    const canOpen = useCapability(capabilities.extensionsPages);
    const pages = compact ? extension.pages.filter(supportsPage).slice(0, 1) : extension.pages;
    return <>{pages.map((page) => {
        const path = `/extensions/${encodeURIComponent(extension.extensionId)}/ui/${encodeURIComponent(page.id)}`;
        const supported = supportsPage(page);
        return <NavigationButton key={page.id} to={path} onClick={() => navigate(path)} type="button" variant={compact ? "tonal" : "filled"}
            disabled={!canOpen || !supported || disabled || extension.desiredState !== "enabled" || extension.quarantineState === "quarantined"}
            title={supported ? capabilityUnavailableTitle(canOpen, capabilities.extensionsPages, t) : t("This page needs components unavailable in this GUI.")}>
            {compact ? t("Open") : page.title}{supported ? null : " · " + t("Unsupported page")}
        </NavigationButton>;
    })}</>;
}

export function ExtensionDetailPage({ client, navigate, extensionId }: PageProps & { extensionId: string }) {
    const { t, locale } = useTranslation();
    const [operationId, setOperationId] = useState<string>();
    const [completedOperation, setCompletedOperation] = useState<Operation>();
    const load = useCallback(() => client.extensionGet(extensionId), [client, extensionId]);
    const operationActive = operationId !== undefined && completedOperation === undefined;
    const back = <NavigationButton to="/extensions" onClick={() => navigate("/extensions")} type="button" variant="text">
        <Icon asset={arrowBackIcon} slot="icon" />{t("Extensions")}
    </NavigationButton>;

    return <>
        {operationId === undefined ? null : <OperationFollow client={client} key={operationId}
            onTerminal={setCompletedOperation} operationId={operationId} background />}
        {completedOperation?.state === "succeeded" && completedOperation.kind === "extensions.uninstall" ? (
            <section className="utility-workspace page-surface--utility">
                <PageHeader title={t("Extension detail")} leading={back} />
                <p role="status">{t("Extension uninstalled.")}</p>
            </section>
        ) : <UtilityWorkspace changes={["extensions"]} title={t("Extension detail")} back={back} load={load}>
            {({ extension, installationSource }, refresh) => {
                const displayName = localizedDisplayText(extension, "displayName", locale) ?? extension.displayName;
                const description = localizedDisplayText(extension, "description", locale);
                const details = [
                    [t("Version"), extension.version],
                    [t("Run mode"), t(runModeLabel(extension))],
                    [t("Desired state"), t(extension.desiredState.replaceAll("_", " "))],
                    [t("Runtime"), t(extension.runtimeState)],
                    [t("Quarantine"), t(extension.quarantineState)]
                ];
                return <div className="extension-workspace extension-detail">
                    <section className="extension-overview" aria-labelledby="extension-name">
                        <div className="extension-identity-block">
                            <span className="extension-emblem"><Icon asset={extensionIcon} /></span>
                            <div className="extension-identity-text">
                                <h2 id="extension-name" lang="">{displayName}</h2>
                                {displayName === extensionId ? null : <code className="extension-package-id">{extensionId}</code>}
                            </div>
                        </div>
                        <div className="extension-overview-actions">
                            <ExtensionState extension={extension} />
                            <OpenExtensionButton extension={extension} navigate={navigate} disabled={operationActive} />
                        </div>
                        {description === undefined ? null : <p className="extension-description" lang="">{description}</p>}
                    </section>
                    <ExtensionActions client={client} extension={extension} sourceUrl={installationSource?.url} onChanged={refresh}
                        onAccepted={(id) => { setOperationId(id); setCompletedOperation(undefined); }} operationActive={operationActive} />
                    <section className="extension-detail-panel" aria-labelledby="extension-details-heading">
                        <h2 id="extension-details-heading">{t("Details")}</h2>
                        <dl className="extension-facts">{details.map(([label, value]) => (
                            <div key={label}><dt>{label}</dt><dd>{value}</dd></div>
                        ))}</dl>
                        {installationSource === undefined ? null : <dl className="extension-facts extension-source-facts">
                            <div><dt>{t("Installation source")}</dt><dd>{installationSource.url}</dd></div>
                            <div><dt>{t("Source version")}</dt><dd>{installationSource.version}</dd></div>
                        </dl>}
                    </section>
                    <ExtensionContributions value={extension} />
                </div>;
            }}
        </UtilityWorkspace>}
    </>;
}
