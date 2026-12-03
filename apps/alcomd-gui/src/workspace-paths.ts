export const resourcesRoot = "/resources";
export const settingsRoot = "/settings";

export const resourcePaths = {
    repositories: "/resources/repositories",
    "user-packages": "/resources/user-packages",
    templates: "/resources/templates"
} as const;

export type ResourceSection = keyof typeof resourcePaths;

export function repositoryDetailPath(repositoryId: string): string {
    return `${resourcePaths.repositories}/${encodeURIComponent(repositoryId)}`;
}

export const settingsPaths = {
    general: "/settings/general",
    associations: "/settings/associations",
    appearance: "/settings/appearance",
    clients: "/settings/clients"
} as const;

export type SettingsCategory = keyof typeof settingsPaths;

export function defaultWorkspacePath(pathname: string): string | undefined {
    switch (pathname.replace(/\/+$/, "")) {
        case resourcesRoot: return resourcePaths.repositories;
        case settingsRoot: return settingsPaths.general;
        default: return undefined;
    }
}
