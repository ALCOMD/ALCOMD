import { RPC_CAPABILITIES } from "@alcomd/sdk";
import { createContext, useContext, type ReactNode } from "react";
import type { Translate } from "./i18n";

export const capabilities = {
    backupsCreate: "backups.create.v1",
    backupsRestore: "backups.restore.v1",
    extensionsRemoteInstall: RPC_CAPABILITIES.extensionsRemoteInstall,
    extensionsLifecycle: RPC_CAPABILITIES.extensionsLifecycle,
    extensionsPermissions: RPC_CAPABILITIES.extensionsPermissions,
    extensionsPermissionsRead: RPC_CAPABILITIES.extensionsPermissionsRead,
    extensionsPortableUi: "extensions.ui.portable.v1",
    operations: "operations.v1",
    logsRead: RPC_CAPABILITIES.logsRead,
    packagesApply: "packages.apply.v1",
    packagesCandidates: RPC_CAPABILITIES.packagesCandidates,
    packagesPlan: "packages.plan.v1",
    projectInventory: "packages.project-inventory.v1",
    templateEdit: "project-templates.edit.v1",
    packagesUserPackages: "packages.user-packages.v1",
    projectsCopy: "projects.copy.v1",
    projectsDelete: "projects.delete.v1",
    projectsUnityMigration: "projects.unity-migration.v1",
    projectsRead: "projects.read.v1",
    projectsRegistry: "projects.registry.v1",
    projectsInitializeVpm: "projects.initialize-vpm.v1",
    repositoriesRead: "repositories.read.v1",
    repositoriesListFiles: RPC_CAPABILITIES.repositoriesListFiles,
    repositoriesListImport: RPC_CAPABILITIES.repositoriesListImport,
    repositoriesRegistry: "repositories.registry.v1",
    eventsReplay: "events.replay.v1",
    stateCheck: "state.check.v1",
    clientCatalog: "clients.catalog.v1",
    desktopActions: "desktop.actions.v1",
    projectsCreate: "projects.create.v1",
    projectTemplates: "projectTemplates.v1",
    unityLaunch: "unity.launch.v1",
    unityHubOpen: "unity.hub.open.v1",
    unityManage: "unity.manage.v1",
    unityRead: "unity.read.v1"
} as const;

export type CapabilitySnapshot =
    | { readonly kind: "ready"; readonly values: ReadonlySet<string> }
    | { readonly kind: "status-unavailable"; readonly startupRejected?: boolean };

const CapabilityContext = createContext<CapabilitySnapshot | undefined>(undefined);
const ReconnectContext = createContext<(() => void) | undefined>(undefined);

export function CapabilityProvider({ children, value, reconnect }: { children: ReactNode; value?: CapabilitySnapshot; reconnect(): void }) {
    return <ReconnectContext.Provider value={reconnect}><CapabilityContext.Provider value={value}>{children}</CapabilityContext.Provider></ReconnectContext.Provider>;
}

export function useReconnect(): (() => void) | undefined {
    return useContext(ReconnectContext);
}

export function useCapability(capability: string): boolean {
    const snapshot = useContext(CapabilityContext);
    return snapshot?.kind === "ready" && snapshot.values.has(capability);
}

export type CapabilityState = "checking" | "available" | "unavailable" | "status-unavailable";

export function useCapabilityState(capability: string): CapabilityState {
    return useCapabilitiesState([capability]);
}

export function useCapabilitiesState(required: readonly string[]): CapabilityState {
    return useCapabilityCheck(required).state;
}

export function useCapabilityCheck(required: readonly string[]): { readonly missing: readonly string[]; readonly state: CapabilityState } {
    const snapshot = useContext(CapabilityContext);
    if (snapshot === undefined) return { missing: [], state: "checking" };
    if (snapshot.kind === "status-unavailable") return { missing: [], state: "status-unavailable" };
    const missing = required.filter((capability) => !snapshot.values.has(capability));
    return { missing, state: missing.length === 0 ? "available" : "unavailable" };
}

export function capabilityUnavailableTitle(available: boolean, capability: string, t?: Translate): string | undefined {
    return available ? undefined : t === undefined ? `Unavailable because ${capability} was not negotiated.`
        : t("Unavailable because {capability} was not negotiated.", { capability });
}
