import { isCoreStartupError, normalizeRequestError } from "./request-errors";
import { OperationLogsRoute } from "./OperationLogsRoute";
import { WindowTitleBar } from "./WindowTitleBar";
import { OnboardingGate } from "./Onboarding";
import { nativeOnboardingStore, type OnboardingStore } from "./onboarding-progress";
import { createTranslator, LocaleProvider, preferredLocale, useTranslation } from "./i18n";
import {
    applyAppearance,
    applyMotion,
    defaultAppearance,
    productFamily,
    resolveThemeSourceColor,
    type AppearanceSettings
} from "@alcomd/ui";
import {
    extensionIcon,
    infoIcon,
    logIcon,
    packagesIcon,
    projectsIcon,
    settingsIcon,
    taskCenterIcon,
    type IconAsset
} from "@alcomd/ui/icons";
import type { ReactNode } from "react";
import { createContext, Suspense, useCallback, useContext, useDeferredValue, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { SettingsAutosave } from "./settings-autosave";
import { guiVersion } from "./build-info";
import { RouteErrorBoundary } from "./RouteErrorBoundary";
import { CoreEvents } from "./core-events";
import { TaskProgressDialog } from "./TaskProgressDialog";
import { AppNotifications } from "./app-notifications";
import { AppNotificationOutlet } from "./AppNotifications";
import { CoreEventsProvider, useCoreEvents, useCoreInvalidation } from "./core-events-ui";

import { AboutPage, OperationDetailPage, OperationsPage, ProjectDetailPage, ProjectPackagesPage, primePackageWorkspaceRead, routePreloadRead, ProjectsPage, ProjectUnityPage, RepositoriesPage, RepositoryDetailPage, RouteState, SettingsPage, TemplatesPage, UserPackagesPage, type PackageWorkspaceValue } from "./CorePages";
import { ExtensionDetailPage, ExtensionsPage } from "./ExtensionWorkspace";
import { ExtensionPage } from "./ExtensionPage";
import { PageHeader } from "./PageHeader";
import { PageLoadingState } from "./LoadingState";
import { createPageRead, PageReadContext, primePageRead, type PageReadScope } from "./PageRead";
import { PreloadContext, RoutePreloadContext, useRoutePreload } from "./Preload";
import { PreloadCache, isPreloadClaimed, preloadWork } from "./preload-cache";
import { ScrollArea, useScrollArea } from "./ScrollArea";
import { navigationLabels } from "./navigation-labels";
import { DialogCloseButton, Button, Dialog as MaterialDialog, Icon, NavigationList, NavigationListItem } from "./Material";
import { guiRpcClient, type GuiRpcClient } from "./rpc";
import type { SettingsGetResult } from "./core-models";
import { nativeWindowStateMemory } from "./native-window-state";
import { DesktopLinkDialog, nativeDesktopLinks, type DesktopLinkInbox } from "./DesktopLinkDialog";
import { defaultWorkspacePath, repositoryDetailPath, resourcePaths, resourcesRoot, settingsPaths, settingsRoot, type ResourceSection, type SettingsCategory } from "./workspace-paths";
import type { WindowStateMemory } from "./window-state";
import {
    capabilities,
    CapabilityProvider,
    type CapabilitySnapshot,
    useCapabilityCheck,
    useCapabilityState
} from "./capabilities";

const DISCARD_MESSAGE = "Discard the unsaved changes?";
const RouteFallbackContext = createContext<ReactNode>(null);

type Route =
    | { kind: "projects" }
    | { kind: "project-detail"; projectId: string }
    | { kind: "project-packages"; projectId: string }
    | { kind: "project-unity"; projectId: string; afterMigrationOpen: boolean }
    | { kind: "resources"; section: ResourceSection }
    | { kind: "repository-detail"; repositoryId: string }
    | { kind: "operations" }
    | { kind: "logs" }
    | { kind: "operation-detail"; operationId: string }
    | { kind: "extensions" }
    | { kind: "extension-detail"; extensionId: string }
    | { kind: "extension-ui"; extensionId: string; pageId: string }
    | { kind: "settings"; category: SettingsCategory }
    | { kind: "about" }
    | { kind: "not-found"; path: string };

interface AppProps {
    client?: GuiRpcClient;
    desktopLinks?: DesktopLinkInbox;
    onboardingStore?: OnboardingStore;
}

export function App({ client: sourceClient = guiRpcClient, desktopLinks = nativeDesktopLinks, onboardingStore = nativeOnboardingStore }: AppProps) {
    const [connectionGeneration, setConnectionGeneration] = useState(0);
    const events = useMemo(() => new CoreEvents(sourceClient), [sourceClient]);
    const notifications = useMemo(() => new AppNotifications(events), [events]);
    const client = notifications.client;
    const preloads = useMemo(() => new PreloadCache(), [client, connectionGeneration]);
    useEffect(() => { preloads.activate(); return () => preloads.dispose(); }, [preloads]);
    useEffect(() => events.subscribePreloadInvalidation(() => preloads.dropInvalid()), [events, preloads]);
    const settingsConnection = useRef({ client, generation: connectionGeneration });
    const settingsAuthority = useRef<SettingsGetResult | undefined>(undefined);
    useEffect(() => { preloads.dropInvalid(); }, [preloads, settingsAuthority.current?.revision]);
    const settingsWriterRef = useRef<SettingsAutosave | undefined>(undefined);
    const windowMemory = useRef<WindowStateMemory | undefined>(undefined);
    if (settingsConnection.current.client !== client || settingsConnection.current.generation !== connectionGeneration) {
        settingsConnection.current = { client, generation: connectionGeneration };
        settingsAuthority.current = undefined;
    }
    const [navigation, setNavigation] = useState(() => {
        const route = readRoute(window.location.pathname, window.location.search);
        const read = createPageRead();
        return { route, read, workspaceRead: read, client, connectionGeneration };
    });
    useEffect(replaceWorkspaceRootInHistory, []);
    // A new connection must not reuse an initial result read from the previous daemon/client.
    if (navigation.client !== client || navigation.connectionGeneration !== connectionGeneration) {
        const read = createPageRead();
        setNavigation({ ...navigation, client, connectionGeneration, read, workspaceRead: read });
    }
    const deferredNavigation = useDeferredValue(navigation);
    const [expiredVisit, setExpiredVisit] = useState<number>();
    // Preserve the populated page for at most the shared 100ms navigation budget.
    // An urgent update at the deadline lets Suspense expose the destination fallback
    // even when its metadata is still pending. Local loading boundaries can expose
    // the destination toolbar independently of its slower list content.
    useEffect(() => {
        if (navigation.read === deferredNavigation.read) return;
        const timer = window.setTimeout(() => setExpiredVisit(navigation.read.visit), Math.max(0, navigation.read.deferUntil - performance.now()));
        return () => window.clearTimeout(timer);
    }, [navigation, deferredNavigation]);
    const visibleNavigation = navigation.read === deferredNavigation.read || expiredVisit === navigation.read.visit ? navigation : deferredNavigation;
    const navigating = navigation !== visibleNavigation;
    const route = navigation.route;
    const setRoute = (next: Route) => {
        if (routePath(route) === routePath(next)) {
            if (!navigating) window.requestAnimationFrame(focusRouteTitle);
            return;
        }
        const read = createPageRead();
        // Settings forms share the workspace, while read-only panels belong to each tab visit.
        const workspaceRead = route.kind === "settings" && next.kind === "settings" ? navigation.workspaceRead : read;
        const intent = describePreload(routePath(next));
        if ((next.kind === "project-detail" || next.kind === "project-packages") && negotiatedCapabilities?.kind === "ready"
            && negotiatedCapabilities.values.has(capabilities.projectsRead) && negotiatedCapabilities.values.has(capabilities.repositoriesRead)) {
            const prepared = intent && preloads.take<PackageWorkspaceValue>(intent.key);
            primePackageWorkspaceRead(client, events, read, next.projectId, negotiatedCapabilities.values.has(capabilities.packagesCandidates), prepared);
        } else if (intent) {
            const prepared = preloads.take<unknown>(intent.key);
            if (prepared) void primePageRead(read, intent.slot ?? "primary", () => prepared);
        }
        setNavigation({ route: next, client, connectionGeneration, read, workspaceRead });
    };
    const [pendingRoute, setPendingRoute] = useState<Route>();
    const [appearance, setAppearance] = useState<AppearanceSettings>(defaultAppearance);
    const [locale, setLocale] = useState(() => preferredLocale(navigator.language));
    const t = createTranslator(locale);
    const [negotiatedCapabilities, setNegotiatedCapabilities] = useState<CapabilitySnapshot>();
    const describePreload = (path: string) => {
        if (negotiatedCapabilities?.kind !== "ready") return undefined;
        const target = new URL(path, window.location.origin);
        if (target.origin !== window.location.origin) return undefined;
        const pathname = defaultWorkspacePath(target.pathname) ?? target.pathname;
        if (visibleNavigation.route.kind === "settings" && (pathname === settingsPaths.general || pathname === settingsPaths.appearance)) return undefined;
        const descriptor = routePreloadRead(client, events, pathname, (capability) => negotiatedCapabilities.values.has(capability));
        if (!descriptor) return undefined;
        const stamp = events.preloadVersion(descriptor.scopes);
        const settingsRevision = settingsAuthority.current?.revision;
        const key = JSON.stringify([pathname, descriptor.key, connectionGeneration, stamp, settingsRevision]);
        const valid = () => stamp === events.preloadVersion(descriptor.scopes) && settingsRevision === settingsAuthority.current?.revision;
        return { key, slot: descriptor.slot, valid, load: async (signal: AbortSignal) => {
            const current = () => !signal.aborted && (isPreloadClaimed(signal) || valid());
            if (!current()) throw new DOMException("Preload expired", "AbortError");
            let work: Promise<unknown> | undefined;
            try {
                const value = await events.consistentRead(descriptor.scopes, async () => {
                    const prepared = await descriptor.load(signal);
                    work = preloadWork(prepared);
                    return prepared;
                }, current);
                if (!current()) throw new DOMException("Preload expired", "AbortError");
                return value;
            } catch (error) {
                // Discarding metadata cannot release a still-running child list's slot.
                await work?.catch(() => {});
                throw error;
            }
        } };
    };
    const reconnect = useCallback(() => {
        events.resetStartupFailure();
        setConnectionGeneration((generation) => generation + 1);
    }, [events]);
    const dirtyRef = useRef(false);
    const [hasUnsavedChanges, setHasUnsavedChanges] = useState(false);
    const handleDirtyChange = useCallback((dirty: boolean) => {
        dirtyRef.current = dirty;
        setHasUnsavedChanges(dirty);
    }, []);

    useEffect(() => {
        applyAppearance(document.documentElement, appearance);
    }, [appearance]);

    const applySettings = useCallback((value: SettingsGetResult) => {
        if (settingsConnection.current.client !== client || settingsConnection.current.generation !== connectionGeneration) return;
        if (settingsAuthority.current !== undefined && value.revision < settingsAuthority.current.revision) return;
        settingsAuthority.current = value;
        settingsWriterRef.current?.seed(value);
        const nextLocale = value.settings.locale === "system"
            ? preferredLocale(navigator.language)
            : value.settings.locale;
        setLocale(nextLocale);
        applyMotion(value.settings.appearance.motion);
        void windowMemory.current?.apply(value.settings.window.rememberState, value.settings.window.fullscreen);
    }, [client, connectionGeneration]);

    const settingsWriter = useMemo(() => new SettingsAutosave(client, applySettings), [client, applySettings]);
    if (settingsWriterRef.current !== settingsWriter) {
        settingsWriterRef.current?.stop();
        settingsWriterRef.current = settingsWriter;
    }
    const settingsSave = useSyncExternalStore(settingsWriter.subscribe, settingsWriter.getSnapshot);
    useEffect(() => {
        if (settingsSave.saving) return;
        if (settingsSave.failed && settingsSave.error) notifications.failure("Save settings", settingsSave.error);
        else notifications.clear("Save settings");
    }, [notifications, settingsSave.error, settingsSave.failed, settingsSave.saving]);

    useEffect(() => {
        const fullscreen = (event: KeyboardEvent) => {
            if (event.key !== "F11" || event.repeat || event.altKey || event.ctrlKey || event.shiftKey || event.metaKey || event.defaultPrevented) return;
            event.preventDefault();
            const current = settingsWriter.getSnapshot().settings;
            if (current === undefined) return;
            settingsWriter.change({ window: { fullscreen: !current.window.fullscreen } });
        };
        window.addEventListener("keydown", fullscreen);
        return () => window.removeEventListener("keydown", fullscreen);
    }, [settingsWriter]);

    const visibleTheme = settingsSave.settings?.appearance;
    useEffect(() => {
        if (visibleTheme !== undefined) setAppearance({ mode: visibleTheme.mode, sourceColor: resolveThemeSourceColor(visibleTheme.sourceColor), scheme: visibleTheme.scheme });
    }, [visibleTheme?.mode, visibleTheme?.sourceColor, visibleTheme?.scheme]);

    useEffect(() => { document.documentElement.lang = locale; }, [locale]);

    useEffect(() => {
        const memory = nativeWindowStateMemory(() => {});
        windowMemory.current = memory;
        if (settingsAuthority.current !== undefined) void memory?.apply(settingsAuthority.current.settings.window.rememberState, settingsAuthority.current.settings.window.fullscreen);
        return () => { memory?.dispose(); if (windowMemory.current === memory) windowMemory.current = undefined; };
    }, []);

    useEffect(() => {
        let active = true;
        void client.settingsGet().then((value) => {
            if (active) applySettings(value);
        }).catch(() => {
            // The durable Settings page exposes reconnect/error state; shell defaults remain safe.
            if (active) void windowMemory.current?.startupReadFailed();
        });
        return () => { active = false; };
    }, [applySettings, client, connectionGeneration]);

    useEffect(() => {
        let active = true;
        setNegotiatedCapabilities(undefined);
        // Bootstrap the connection independently of the retiring session's read queue.
        // Navigation keeps these capabilities until an explicit reconnect.
        void sourceClient.systemStatus().then((status) => {
            if (active) setNegotiatedCapabilities({ kind: "ready", values: new Set(status.capabilities) });
        }).catch((caught: unknown) => {
            if (!active) return;
            const error = normalizeRequestError(caught);
            const startupRejected = isCoreStartupError(error.code);
            if (startupRejected) events.rejectStartup(error);
            setNegotiatedCapabilities({ kind: "status-unavailable", startupRejected });
        });
        return () => { active = false; };
    }, [sourceClient, connectionGeneration, events]);

    useEffect(() => {
        const onPopState = () => {
            replaceWorkspaceRootInHistory();
            const next = readRoute(window.location.pathname, window.location.search);
            // In-page anchors keep their native focus and must not start route navigation.
            if (routePath(next) === routePath(route)) return;
            if (dirtyRef.current) {
                window.history.pushState(null, "", routePath(route));
                setPendingRoute(next);
                return;
            }
            handleDirtyChange(false);
            setRoute(next);
        };
        window.addEventListener("popstate", onPopState);
        return () => window.removeEventListener("popstate", onPopState);
    }, [route, client, connectionGeneration, events, handleDirtyChange, negotiatedCapabilities]);

    useEffect(() => {
        const beforeUnload = (event: BeforeUnloadEvent) => {
            if (dirtyRef.current) {
                event.preventDefault();
            }
        };
        window.addEventListener("beforeunload", beforeUnload);
        return () => window.removeEventListener("beforeunload", beforeUnload);
    }, []);

    const navigateRoute = (next: Route) => {
        if (dirtyRef.current) {
            setPendingRoute(next);
            return;
        }
        handleDirtyChange(false);
        const path = routePath(next);
        if (path !== window.location.pathname + window.location.search + window.location.hash) window.history.pushState(null, "", path);
        setRoute(next);
    };

    const discardAndNavigate = () => {
        if (pendingRoute === undefined) return;
        handleDirtyChange(false);
        window.history.pushState(null, "", routePath(pendingRoute));
        setRoute(pendingRoute);
        setPendingRoute(undefined);
    };

    const navigate = (path: string) => {
        const target = new URL(path, window.location.origin);
        navigateRoute(readRoute(target.pathname, target.search));
    };

    return (
        <LocaleProvider locale={locale}><CapabilityProvider reconnect={reconnect} value={negotiatedCapabilities}>
            <CoreEventsProvider events={events} enabled={negotiatedCapabilities !== undefined &&
                (negotiatedCapabilities.kind === "ready" || !negotiatedCapabilities.startupRejected)}>
            <PreloadContext.Provider value={preloads}><RoutePreloadContext.Provider value={describePreload}>
            <div className="app-shell">
                <WindowTitleBar />
                <OnboardingGate store={onboardingStore}
                    client={client} settingsWriter={settingsWriter} onSettingsApplied={applySettings}
                    onComplete={() => {
                        window.history.replaceState(null, "", "/projects");
                        setRoute({ kind: "projects" });
                    }}>{(restartOnboarding) => <>
                <div className="app-body">
                    <PrimaryNavigation
                        client={client}
                        current={route}
                        navigate={navigate}
                    />
                    <main className="main-content" id="main-content" aria-busy={navigating} tabIndex={-1}>
                        <div className="route-content" inert={navigating && navigation.workspaceRead !== visibleNavigation.workspaceRead}>
                            <RouteFallbackContext.Provider value={<RouteLoadingShell route={visibleNavigation.route} />}>
                            <Suspense fallback={<RouteLoadingShell route={visibleNavigation.route} />}>
                                <PageReadContext.Provider value={visibleNavigation.workspaceRead}>
                                    <RouteErrorBoundary key={visibleNavigation.workspaceRead.visit}><RouteContent
                                        client={client}
                                        locale={locale}
                                        navigate={navigate}
                                        onDirtyChange={handleDirtyChange}
                                        onSettingsApplied={applySettings}
                                        restartOnboarding={hasUnsavedChanges ? undefined : restartOnboarding}
                                        settingsWriter={settingsWriter}
                                        read={visibleNavigation.read}
                                        route={visibleNavigation.route}
                                    /></RouteErrorBoundary>
                                </PageReadContext.Provider>
                            </Suspense>
                            </RouteFallbackContext.Provider>
                        </div>
                    </main>
                </div>
                <MaterialDialog onClose={() => setPendingRoute(undefined)} open={pendingRoute !== undefined} title={t("Discard unsaved changes?")}>
                    <p>{t(DISCARD_MESSAGE)}</p>
                    <div className="dialog-actions">
                        <DialogCloseButton variant="text">{t("Keep editing")}</DialogCloseButton>
                        <DialogCloseButton afterClose={discardAndNavigate}>{t("Discard changes")}</DialogCloseButton>
                    </div>
                </MaterialDialog>
                {desktopLinks ? <DesktopLinkDialog client={client} inbox={desktopLinks} blocked={hasUnsavedChanges} /> : null}
                <TaskProgressDialog events={events} navigate={navigate} />
                </>}</OnboardingGate>
                <AppNotificationOutlet notifications={notifications} navigate={navigate} />
            </div>
            </RoutePreloadContext.Provider></PreloadContext.Provider>
            </CoreEventsProvider>
        </CapabilityProvider></LocaleProvider>
    );
}

function RouteLoadingShell({ route }: { route: Route }) {
    const { t } = useTranslation();
    const title = route.kind === "projects" ? navigationLabels.projects
        : route.kind === "resources" ? navigationLabels.resources
        : route.kind === "settings" ? navigationLabels.settings
        : ["project-detail", "project-packages"].includes(route.kind) ? "Project packages"
        : route.kind === "repository-detail" ? "Repository"
        : route.kind === "project-unity" ? "Project Unity"
        : route.kind === "operations" ? navigationLabels.taskCenter
        : route.kind === "logs" ? navigationLabels.logs
        : route.kind === "operation-detail" ? "Operation detail"
        : route.kind === "about" ? navigationLabels.about : navigationLabels.extensions;
    return <section className="utility-workspace page-surface--utility"><PageHeader className="utility-workspace-toolbar" title={t(title)} /><PageLoadingState title={t("Loading page…")} /></section>;
}

function IntentNavigationItem({ path, ...props }: Parameters<typeof NavigationListItem>[0] & { path: string }) {
    const { pin: _pin, prepare: _prepare, ...intent } = useRoutePreload(path, !props.disabled && !props.selected);
    return <NavigationListItem {...props} {...intent} />;
}

function PrimaryNavigation({ client, current, navigate }: {
    client: GuiRpcClient; current: Route; navigate(path: string): void;
}) {
    const { t } = useTranslation();
    const scrollRef = useScrollArea<HTMLElement>();
    const items: readonly NavigationItem[] = [
        { icon: projectsIcon, label: navigationLabels.projects, path: "/projects", section: "projects" },
        { icon: packagesIcon, label: navigationLabels.resources, path: resourcesRoot, section: "resources" },
        { icon: settingsIcon, label: navigationLabels.settings, path: settingsRoot, section: "settings" },
        { icon: logIcon, label: navigationLabels.logs, path: "/logs", section: "logs" },
    ];
    return (
        <aside className="primary-navigation" id="primary-navigation" ref={scrollRef}>
            <a className="skip-link" href="#main-content">{t("Skip to content")}</a>
            <nav aria-label={t("Primary")}>
                <NavigationList className="navigation-list">
                    {items.map((item) => {
                        const selected = routeSection(current) === item.section;
                        return (
                            <IntentNavigationItem path={item.path}
                                aria-label={t(item.label)}
                                aria-current={selected ? "page" : undefined}
                                className="navigation-item"
                                key={item.path}
                                onClick={() => navigate(item.path)}
                                selected={selected}
                                title={t(item.label)}
                            >
                                <Icon asset={item.icon} size={24} slot="start" />
                                <span className="navigation-item-label" slot="headline">{t(item.label)}</span>
                            </IntentNavigationItem>
                        );
                    })}
                </NavigationList>
            </nav>
            <div className="navigation-spacer" />
            <NavigationFooter client={client} current={current} navigate={navigate} />
        </aside>
    );
}

interface NavigationItem {
    readonly icon: IconAsset;
    readonly label: string;
    readonly path: string;
    readonly section: "projects" | "resources" | "settings" | "logs";
}

function NavigationFooter({ client, current, navigate }: { client: GuiRpcClient; current: Route; navigate(path: string): void }) {
    const { t } = useTranslation();
    const operationsCapability = useCapabilityState(capabilities.operations);
    const events = useCoreEvents();
    const [activeTasks, setActiveTasks] = useState(0);
    const readCount = useCallback(async () => {
        if (operationsCapability !== "available") { setActiveTasks(0); return; }
        const operations = await client.operationsList();
        setActiveTasks(operations.activeCount);
    }, [client, operationsCapability]);
    useCoreInvalidation("operations:count", ["operations"], readCount, operationsCapability === "available");
    useEffect(() => {
        if (events) return;
        let active = true;
        const operationsRequest = operationsCapability === "available"
            ? client.operationsList()
            : Promise.resolve({ operations: [], activeCount: 0 });
        setActiveTasks(0);
        void operationsRequest.then((operations) => {
            if (!active) return;
            setActiveTasks(operations.activeCount);
        }).catch(() => { if (active) setActiveTasks(0); });
        return () => { active = false; };
    }, [client, events, operationsCapability]);
    return (
        <footer className="navigation-footer">
            <nav aria-label={t("Utilities")}>
                <NavigationList className="navigation-list navigation-list--footer">
                    <IntentNavigationItem path="/extensions"
                        aria-label={t(navigationLabels.extensions)}
                        aria-current={routeSection(current) === "extensions" ? "page" : undefined}
                        className="navigation-item"
                        onClick={() => navigate("/extensions")}
                        selected={routeSection(current) === "extensions"}
                        title={t(navigationLabels.extensions)}
                    >
                        <Icon asset={extensionIcon} size={24} slot="start" />
                        <span className="navigation-item-label" slot="headline">{t(navigationLabels.extensions)}</span>
                    </IntentNavigationItem>
                    <IntentNavigationItem path="/operations"
                        aria-label={activeTasks === 0 ? t(navigationLabels.taskCenter) : t("Tasks {count} active", { count: activeTasks })}
                        aria-current={routeSection(current) === "tasks" ? "page" : undefined}
                        className="navigation-item"
                        disabled={operationsCapability !== "available"}
                        onClick={() => navigate("/operations")}
                        selected={routeSection(current) === "tasks"}
                        title={operationsCapability === "unavailable" ? t("{capability} was not negotiated by the connected daemon.", { capability: capabilities.operations }) : t(navigationLabels.taskCenter)}
                    >
                        <Icon asset={taskCenterIcon} size={24} slot="start" />
                        <span className="navigation-item-label" slot="headline">{t(navigationLabels.taskCenter)}</span>
                        {activeTasks === 0 ? null : <span aria-hidden="true" className="navigation-item-meta" slot="end">{activeTasks}</span>}
                    </IntentNavigationItem>
                    <IntentNavigationItem path="/about"
                        aria-label={`${t(navigationLabels.about)} ${guiVersion}`}
                        aria-current={routeSection(current) === "about" ? "page" : undefined}
                        className="navigation-item"
                        onClick={() => navigate("/about")}
                        selected={routeSection(current) === "about"}
                        title={`${t(navigationLabels.about)} ${guiVersion}`}
                    >
                        <Icon asset={infoIcon} size={24} slot="start" />
                    <span className="navigation-item-label" slot="headline">{t(navigationLabels.about)}</span>
                    <span aria-hidden="true" className="navigation-item-meta" slot="end">{guiVersion}</span>
                    </IntentNavigationItem>
                </NavigationList>
            </nav>
        </footer>
    );
}

function RouteContent({
    client,
    locale,
    navigate,
    onDirtyChange,
    onSettingsApplied,
    restartOnboarding,
    settingsWriter,
    read,
    route
}: {
    client: GuiRpcClient;
    locale: string;
    navigate(path: string): void;
    onDirtyChange(dirty: boolean): void;
    onSettingsApplied(value: SettingsGetResult): void;
    restartOnboarding?(): Promise<void>;
    settingsWriter: SettingsAutosave;
    read: PageReadScope;
    route: Route;
}) {
    const { t } = useTranslation();
    // The workspace mounts for a new visit. Settings subroutes keep the active control focused.
    useEffect(() => {
        const frame = window.requestAnimationFrame(focusRouteTitle);
        return () => window.cancelAnimationFrame(frame);
    }, []);
    const props = { client, navigate };
    switch (route.kind) {
        case "projects": return <CapabilityRoute required={[capabilities.projectsRead]}><ProjectsPage {...props} /></CapabilityRoute>;
        case "project-detail": return <CapabilityRoute required={[capabilities.projectsRead, capabilities.repositoriesRead]}><ProjectDetailPage {...props} projectId={route.projectId} /></CapabilityRoute>;
        case "project-packages": return <CapabilityRoute required={[capabilities.projectsRead, capabilities.repositoriesRead]}><ProjectPackagesPage {...props} projectId={route.projectId} /></CapabilityRoute>;
        case "project-unity": return <CapabilityRoute required={[capabilities.projectsRead, capabilities.unityRead]}><ProjectUnityPage {...props} afterMigrationOpen={route.afterMigrationOpen} projectId={route.projectId} /></CapabilityRoute>;
        case "resources": {
            switch (route.section) {
                case "repositories": return <CapabilityRoute required={[capabilities.repositoriesRead]}><RepositoriesPage {...props} /></CapabilityRoute>;
                case "templates": return <TemplatesPage {...props} />;
                case "user-packages": return <CapabilityRoute required={[capabilities.packagesUserPackages]}><UserPackagesPage {...props} /></CapabilityRoute>;
            }
        }
        case "repository-detail": return <CapabilityRoute required={[capabilities.repositoriesRead]}><RepositoryDetailPage {...props} repositoryId={route.repositoryId} /></CapabilityRoute>;
        case "operations": return <CapabilityRoute required={[capabilities.operations]}><OperationsPage {...props} /></CapabilityRoute>;
        case "logs": return <CapabilityRoute required={[capabilities.logsRead]}><OperationLogsRoute client={props.client} /></CapabilityRoute>;
        case "operation-detail": return <CapabilityRoute required={[capabilities.operations]}><OperationDetailPage {...props} operationId={route.operationId} /></CapabilityRoute>;
        case "extensions": return <CapabilityRoute required={[capabilities.extensionsLifecycle]}><ExtensionsPage {...props} /></CapabilityRoute>;
        case "extension-detail": return <CapabilityRoute required={[capabilities.extensionsLifecycle]}><ExtensionDetailPage {...props} extensionId={route.extensionId} /></CapabilityRoute>;
        case "extension-ui": return <CapabilityRoute required={[capabilities.extensionsLifecycle, capabilities.extensionsPages]}><ExtensionPage {...props} pageId={route.pageId} extensionId={route.extensionId} locale={locale} onDirtyChange={onDirtyChange} /></CapabilityRoute>;
        case "settings": return <CapabilityRoute required={[]}><SettingsPage {...props} category={route.category} read={read} settingsWriter={settingsWriter} onApplied={onSettingsApplied} restartOnboarding={restartOnboarding} /></CapabilityRoute>;
        case "about": return <AboutPage {...props} onSettingsApplied={onSettingsApplied} />;
        case "not-found": return <RouteState kind="error" title={t("Page not found")} detail={t("Use the primary navigation to continue.")} />;
    }
}

function focusRouteTitle() {
    document.querySelector<HTMLElement>("#route-title, #extension-ui-title")?.focus();
}

function CapabilityRoute({ required, children }: { required: readonly string[]; children: ReactNode }) {
    const { t } = useTranslation();
    const fallback = useContext(RouteFallbackContext);
    const { missing, state } = useCapabilityCheck(required);
    if (state === "checking") {
        return fallback ?? <PageLoadingState title={t("Loading")} detail={t("Checking daemon capabilities.")} />;
    }
    if (state === "status-unavailable") {
        return children;
    }
    if (state === "unavailable") {
        const detail = missing.length === 1
            ? t("{capability} was not negotiated by the connected daemon.", { capability: missing[0]! })
            : t("{capabilities} were not negotiated by the connected daemon.", { capabilities: missing.join(", ") });
        return <RouteState kind="error" title={t("Feature unavailable")} detail={detail} />;
    }
    return children;
}

function replaceWorkspaceRootInHistory(): void {
    const { pathname, search, hash } = window.location;
    const target = defaultWorkspacePath(pathname);
    if (target !== undefined) window.history.replaceState(window.history.state, "", target + search + hash);
}

function readRoute(pathname: string, search = ""): Route {
    const notFound: Route = { kind: "not-found", path: pathname + search };
    let segments: string[];
    try { segments = (defaultWorkspacePath(pathname) ?? pathname).split("/").filter(Boolean).map(decodeURIComponent); }
    catch { return notFound; }
    if (segments.length === 0) return { kind: "projects" };
    if (segments.length === 1) {
        switch (`/${segments[0]}`) {
            case "/projects": return { kind: "projects" };
            case "/operations": return { kind: "operations" };
            case "/logs": return { kind: "logs" };
            case "/extensions": return { kind: "extensions" };
            case "/about": return { kind: "about" };
        }
        return notFound;
    }
    if (segments.length === 2) {
        switch (`/${segments[0]}/${segments[1]}`) {
            case resourcePaths.repositories: return { kind: "resources", section: "repositories" };
            case resourcePaths.templates: return { kind: "resources", section: "templates" };
            case resourcePaths["user-packages"]: return { kind: "resources", section: "user-packages" };
            case settingsPaths.general: return { kind: "settings", category: "general" };
            case settingsPaths.associations: return { kind: "settings", category: "associations" };
            case settingsPaths.appearance: return { kind: "settings", category: "appearance" };
            case settingsPaths.clients: return { kind: "settings", category: "clients" };
        }
    }
    if (segments[0] === "projects" && segments[1] !== undefined) {
        if (segments.length === 2) return { kind: "project-detail", projectId: segments[1] };
        if (segments.length === 3 && segments[2] === "packages") return { kind: "project-packages", projectId: segments[1] };
        if (segments.length === 3 && segments[2] === "unity") return { kind: "project-unity", projectId: segments[1], afterMigrationOpen: new URLSearchParams(search).get("afterMigration") === "open" };
    }
    if (segments.length === 3 && `/${segments[0]}/${segments[1]}` === resourcePaths.repositories) return { kind: "repository-detail", repositoryId: segments[2]! };
    if (segments[0] === "operations" && segments.length === 2 && segments[1] !== undefined) return { kind: "operation-detail", operationId: segments[1] };
    if (segments[0] === "extensions" && segments[1] !== undefined) {
        if (segments.length === 2) return { kind: "extension-detail", extensionId: segments[1] };
        if (segments.length === 4 && segments[2] === "ui") return { kind: "extension-ui", extensionId: segments[1], pageId: segments[3]! };
    }
    return notFound;
}

function routePath(route: Route): string {
    switch (route.kind) {
        case "projects": return "/projects";
        case "project-detail": return `/projects/${encodeURIComponent(route.projectId)}`;
        case "project-packages": return `/projects/${encodeURIComponent(route.projectId)}/packages`;
        case "project-unity": return `/projects/${encodeURIComponent(route.projectId)}/unity${route.afterMigrationOpen ? "?afterMigration=open" : ""}`;
        case "resources": return resourcePaths[route.section];
        case "repository-detail": return repositoryDetailPath(route.repositoryId);
        case "operations": return "/operations";
        case "logs": return "/logs";
        case "operation-detail": return `/operations/${encodeURIComponent(route.operationId)}`;
        case "extensions": return "/extensions";
        case "extension-detail": return `/extensions/${encodeURIComponent(route.extensionId)}`;
        case "extension-ui": return `/extensions/${encodeURIComponent(route.extensionId)}/ui/${encodeURIComponent(route.pageId)}`;
        case "settings": return settingsPaths[route.category];
        case "about": return "/about";
        case "not-found": return route.path;
    }
}

function routeSection(route: Route): string {
    switch (route.kind) {
        case "project-detail":
        case "project-packages":
        case "project-unity": return "projects";
        case "resources":
        case "repository-detail": return "resources";
        case "operations":
        case "operation-detail": return "tasks";
        case "extension-detail":
        case "extension-ui": return "extensions";
        case "settings": return "settings";
        case "about": return "about";
        default: return route.kind;
    }
}

function sectionLabel(section: string): string {
    switch (section) {
        case "projects": return "Projects";
        case "resources": return "Resources";
        case "extensions": return "Extensions";
        case "settings": return "Settings";
        case "tasks": return navigationLabels.taskCenter;
        case "logs": return navigationLabels.logs;
        case "about": return "About";
        default: return productFamily;
    }
}
