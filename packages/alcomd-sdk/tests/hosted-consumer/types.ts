import { RPC_VERSION, type NativeRpcMethods } from "@alcomd/sdk";
import { connect, type AlcomdClient } from "@alcomd/sdk/node";

async function useInstalledSdk() {
    const client: AlcomdClient = await connect({ clientName: "Hosted Node SDK consumer" });
    try {
        const status: NativeRpcMethods["system.status"]["result"] = await client.request("system.status", {});
        const catalog = await client.request("clients.catalog.list", { kind: "native" });
        const subscription = await client.subscribeEvents();
        subscription.close();
        return { status, catalog, RPC_VERSION };
    } finally {
        client.close();
    }
}

void useInstalledSdk;

const install = {
    projectId: "project",
    expectedContentRevision: 1,
    packageId: "com.example.package",
    versionRange: null,
    source: null
} satisfies NativeRpcMethods["packages.planInstall"]["params"];
const resolve = {
    projectId: install.projectId,
    expectedContentRevision: install.expectedContentRevision,
} satisfies NativeRpcMethods["packages.planResolve"]["params"];
// @ts-expect-error Local installation requires the declared source kind.
const invalidSource: NativeRpcMethods["extensions.planInstall"]["params"]["sourceKind"] = "invalid";
const dispatch: NativeRpcMethods["extensions.pages.dispatch"]["params"] = {
    extensionId: "org.example.viewer",
    pageId: "summary",
    sessionId: "session",
    expectedRevision: 4,
    action: "next",
    values: { showAll: true },
    idempotencyKey: "example"
};
// @ts-expect-error The projects update requires the auto-discovery setting.
const emptyProjects: NonNullable<NativeRpcMethods["settings.update"]["params"]["update"]["projects"]> = {};
void [resolve, invalidSource, dispatch, emptyProjects];
