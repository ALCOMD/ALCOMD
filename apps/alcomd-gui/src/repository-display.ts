import type { RepositorySnapshot } from "./core-models";

export function isIntrinsicRepository(repository: RepositorySnapshot): boolean {
    return repository.origin.kind === "intrinsic";
}

export function repositoryDefaultName(repository: RepositorySnapshot, fallback: string): string {
    return repository.name ?? repository.declaredId ?? fallback;
}

export function repositoryDisplayName(repository: RepositorySnapshot, fallback: string): string {
    return repository.displayName ?? repositoryDefaultName(repository, fallback);
}
