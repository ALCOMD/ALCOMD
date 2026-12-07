import type { RepositorySnapshot } from "./core-models";
import { localizedDisplayText } from "./localized-display";

export function isIntrinsicRepository(repository: RepositorySnapshot): boolean {
    return repository.origin.kind === "intrinsic";
}

export function repositoryDefaultName(repository: RepositorySnapshot, locale: string, fallback: string): string {
    return localizedDisplayText(repository, "name", locale) ?? repository.declaredId ?? fallback;
}

export function repositoryDisplayName(repository: RepositorySnapshot, locale: string, fallback: string): string {
    return repository.displayName ?? repositoryDefaultName(repository, locale, fallback);
}
