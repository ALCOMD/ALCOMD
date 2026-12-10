import type { CandidateBulkIntent, CandidateChoice, CandidateCursor, CandidateSnapshot, CandidateSource, PackageCandidateEvidence, PackageCandidateSummary, ProjectCandidatePage, ProjectCandidateRequest, PackageUpdateEvidence } from "@alcomd/sdk";
import type { PackageBulkIntent, PackageSourceSelector } from "./core-models";
import type { GuiRpcClient } from "./rpc";
import type { Translate } from "./i18n-types";

export function candidateSource(source: CandidateSource): PackageSourceSelector {
    return source.kind === "repository" ? { kind: source.kind, repositoryId: source.repository_id } : { kind: source.kind, userPackageId: source.user_package_id };
}
export function wireSource(source: PackageSourceSelector): CandidateSource {
    return source.kind === "repository" ? { kind: source.kind, repository_id: source.repositoryId } : { kind: source.kind, user_package_id: source.userPackageId };
}
export function candidateSourceKey(source: CandidateSource): string {
    return source.kind === "repository" ? `repository:${source.repository_id}` : `user-package:${source.user_package_id}`;
}
export function reasonText(reason: string, t: Translate): string {
    const known = ["no_visible_candidate", "source_unavailable", "all_yanked", "prerelease_excluded", "stable_unavailable", "unity_incompatible", "project_unity_unknown", "catalog_incomplete", "metadata_invalid", "classification_unknown", "installed_evidence_unknown", "legacy_metadata", "source_ambiguous", "same_precedence", "installed_newer", "not_installed"];
    return known.includes(reason) ? t(reason.replaceAll("_", " ")) : reason;
}
export function choiceText(choice: CandidateChoice, t: Translate = (message) => message): string {
    return choice.kind === "candidate" ? choice.candidate.version : choice.kind === "ambiguous" ? t("Choose a source") : choice.reasons.map((reason) => reasonText(reason, t)).join(", ");
}
export function updateReason(update: PackageUpdateEvidence, t: Translate = (message) => message): string {
    return update.kind === "target" ? "" : (update.kind === "no_update" ? [update.reason] : update.reasons).map((reason) => reasonText(reason, t)).join(", ");
}
export function bulkPlanIntent(intent: CandidateBulkIntent): PackageBulkIntent {
    switch (intent.kind) {
        case "remove": return intent;
        case "reinstall": return { kind: intent.kind, packageId: intent.packageId, ...(intent.source === undefined ? {} : { source: candidateSource(intent.source) }) };
        case "install":
        case "upgrade": return { kind: intent.kind, packageId: intent.packageId, ...(intent.includePrerelease === undefined ? {} : { includePrerelease: intent.includePrerelease }), ...(intent.source === undefined ? {} : { source: candidateSource(intent.source) }) };
    }
}

// Shared across every workspace/menu. At most two requests, one per traversal.
let inFlight = 0;
const waiting: Array<() => void> = [];
export async function queryCandidates(client: GuiRpcClient, request: ProjectCandidateRequest): Promise<ProjectCandidatePage> {
    if (inFlight >= 2) await new Promise<void>((resolve) => waiting.push(resolve));
    else inFlight += 1;
    try { return await client.packageQueryProjectCandidates(request); }
    finally { const next = waiting.shift(); if (next) next(); else inFlight -= 1; }
}
export interface CandidateSummarySet { items: PackageCandidateSummary[]; snapshot: CandidateSnapshot; catalogComplete: boolean; presentationComplete: boolean }
export interface CandidateSummaryPage extends CandidateSummarySet { nextCursor: CandidateCursor | null }
const candidateItemLimit = 100_000;

export async function readCandidateSummaryPage(client: GuiRpcClient, request: ProjectCandidateRequest): Promise<CandidateSummaryPage> {
    const page = await queryCandidates(client, { ...request, limit: 64 });
    const next = page.nextCursor;
    if (page.view !== "summary" || page.projectId !== request.projectId || page.snapshot.contentRevision !== request.expectedContentRevision
        || (request.expectedSnapshot !== undefined && page.snapshot.fingerprint !== request.expectedSnapshot)
        || (next !== null && (!Number.isSafeInteger(next.offset) || next.offset <= (request.cursor?.offset ?? 0) || next.snapshotFingerprint !== page.snapshot.fingerprint))) {
        throw { code: "package_candidate_evidence_stale" };
    }
    return page;
}

export async function finishCandidateSummary(client: GuiRpcClient, request: ProjectCandidateRequest, first: CandidateSummaryPage, isCurrent: () => boolean): Promise<CandidateSummarySet | undefined> {
    let cursor = first.nextCursor;
    let catalogComplete = first.catalogComplete;
    let presentationComplete = first.presentationComplete;
    const items = [...first.items];
    const seenIds = new Set(items.map((item) => item.packageId));
    if (seenIds.size !== items.length) throw { code: "package_candidate_evidence_stale" };
    while (cursor !== null) {
        if (!isCurrent()) return undefined;
        if (cursor.offset > candidateItemLimit) throw { code: "package_candidate_limit_exceeded" };
        const page = await readCandidateSummaryPage(client, { ...request, expectedSnapshot: first.snapshot.fingerprint, cursor });
        catalogComplete &&= page.catalogComplete;
        presentationComplete &&= page.presentationComplete;
        for (const item of page.items) {
            if (seenIds.has(item.packageId)) throw { code: "package_candidate_evidence_stale" };
            seenIds.add(item.packageId);
            items.push(item);
        }
        if (items.length > candidateItemLimit) throw { code: "package_candidate_limit_exceeded" };
        cursor = page.nextCursor;
    }
    return { items, snapshot: first.snapshot, catalogComplete, presentationComplete };
}
export function actionableVersion(candidate: PackageCandidateEvidence): boolean {
    return candidate.eligibility === "eligible" && ["not_installed", "newer", "older"].includes(candidate.relation);
}

export function validateVersionPage(page: ProjectCandidatePage, expected: { projectId: string; contentRevision: number; packageId: string; fingerprint: string; count: number; offset: number }): asserts page is Extract<ProjectCandidatePage, { view: "versions" }> {
    if (expected.count + page.items.length > candidateItemLimit || (page.nextCursor?.offset ?? 0) > candidateItemLimit) throw { code: "package_candidate_limit_exceeded" };
    if (page.view !== "versions" || page.projectId !== expected.projectId || page.packageId !== expected.packageId || page.snapshot.contentRevision !== expected.contentRevision || page.snapshot.fingerprint !== expected.fingerprint || (page.nextCursor !== null && (!Number.isSafeInteger(page.nextCursor.offset) || page.nextCursor.offset <= expected.offset || page.nextCursor.snapshotFingerprint !== expected.fingerprint))) throw { code: "package_candidate_evidence_stale" };
}
