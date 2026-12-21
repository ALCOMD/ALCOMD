import type { ImportApplyResult, ImportCategory, ImportPreviewResult, ImportSource } from "@alcomd/sdk";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { displayPath } from "./display-path";
import type { SettingsGetResult } from "./core-models";
import { useTranslation, type Translate } from "./i18n";
import { Button, ButtonProgress, Select } from "./Material";
import { normalizeRequestError, requestErrorMessage } from "./request-errors";
import type { GuiRpcClient } from "./rpc";
import "./SelectiveImportSection.css";

type Action = "choose" | "preview" | "apply";
type Review =
    | { kind: "preview"; preview: ImportPreviewResult }
    | { kind: "complete"; merged: ImportApplyResult["merged"]; refreshFailed: boolean }
    | { kind: "error"; action: Action; code: string };

const groups = new Map([
    ["locale", "Language"], ["window", "Window"], ["integrations", "VCC links"],
    ["appearance", "Appearance"], ["unity", "Unity"], ["backups", "Backups"],
    ["packages", "Packages"], ["paths", "Project and backup folders"],
]);

function sourceHint(source: ImportSource, t: Translate) {
    switch (source) {
        case "vcc":
        case "vrc-get": return t("Choose the VRChatCreatorCompanion data folder.");
        case "alcom": return t("Choose the ALCOM data folder.");
        case "alcomd3-beta": return t("Choose the ALCOMD3 data folder containing vrc-get.");
        case "alcomd3": return t("Choose the ALCOMD3 data folder for your account.");
    }
}

function hasItems(preview: ImportPreviewResult) {
    switch (preview.category) {
        case "projects": return preview.projects > 0 || preview.unityInstallations > 0;
        case "resources": return preview.repositories > 0 || preview.localPackages > 0;
        case "templates": return preview.templates > 0;
        case "settings": return preview.groups.length > 0;
        case "theme": return true;
    }
}

function Counts({ rows }: { rows: [string, number][] }) {
    return <dl className="import-counts">{rows.map(([label, value]) =>
        <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>;
}

function PreviewDetails({ preview }: { preview: ImportPreviewResult }) {
    const { t, locale } = useTranslation();
    switch (preview.category) {
        case "projects":
            return <Counts rows={[
                [t("Projects"), preview.projects], [t("Unity installations"), preview.unityInstallations],
                [t("Favorite projects"), preview.favoriteProjects], [t("Projects with launch arguments"), preview.projectsWithLaunchArguments],
            ]} />;
        case "resources":
            return <Counts rows={[[t("Repositories"), preview.repositories], [t("Local packages"), preview.localPackages]]} />;
        case "templates":
            return <Counts rows={[
                [t("Templates"), preview.templates], [t("Template archives"), preview.archives],
                [t("Templates needing review"), preview.skippedDerived],
            ]} />;
        case "settings":
            return <p>{new Intl.ListFormat(locale).format(preview.groups.map((group) => t(groups.get(group) ?? "Settings")))}</p>;
        case "theme":
            return <p>{t("Theme")} · {t({ system: "System", light: "Light", dark: "Dark" }[preview.appearanceMode])}</p>;
    }
}

function ResultDetails({ category, merged }: { category: ImportCategory; merged: ImportApplyResult["merged"] }) {
    const { t } = useTranslation();
    if ("templatesConfirmed" in merged) return <Counts rows={[[t("Templates confirmed"), merged.templatesConfirmed]]} />;
    switch (category) {
        case "projects":
            return <Counts rows={[
                [t("Projects confirmed"), merged.projectsConfirmed],
                [t("Existing projects kept unchanged"), merged.existingProjectsUnchanged],
                [t("Unity installations confirmed"), merged.unityInstallationsConfirmed],
            ]} />;
        case "resources":
            return <Counts rows={[
                [t("Repositories confirmed"), merged.repositoriesConfirmed],
                [t("Local packages confirmed"), merged.localPackagesConfirmed],
            ]} />;
        case "settings":
        case "theme":
            return <p>{merged.settingsChanged || merged.themeChanged
                ? t("Your preferences were updated.") : t("Your preferences already matched the source.")}</p>;
    }
}

function errorMessage(action: Action, code: string) {
    if (action === "choose") return "Could not open the folder picker. Try choosing the folder again.";
    if (code !== "invalid_request") return requestErrorMessage(code);
    return action === "preview"
        ? "Could not read this category. Check the source application and data folder, then preview again."
        : "The preview could not be applied. Check the source data and preview again.";
}

export function SelectiveImportSection({ client, onboarding, onBusyChange, onSettingsApplied, onReviewChange }: {
    client: GuiRpcClient;
    onboarding?: boolean;
    onBusyChange?(busy: boolean): void;
    onReviewChange?(ready: boolean): void;
    onSettingsApplied(value: SettingsGetResult): void;
}) {
    const { t } = useTranslation();
    const titleId = useId();
    const [sourceRoot, setSourceRoot] = useState("");
    const [source, setSource] = useState<ImportSource>("alcomd3");
    const [category, setCategory] = useState<ImportCategory>("projects");
    const [review, setReview] = useState<Review>();
    const [pending, setPending] = useState<Action>();
    const active = useRef(false);
    const feedback = useRef<HTMLDivElement>(null);
    const busy = pending !== undefined;
    const preview = review?.kind === "preview" ? review.preview : undefined;
    const ready = preview !== undefined && hasItems(preview);
    useEffect(() => { onReviewChange?.(ready); }, [ready, onReviewChange]);
    useEffect(() => () => onReviewChange?.(false), [onReviewChange]);
    useEffect(() => { onBusyChange?.(busy); }, [busy, onBusyChange]);
    useEffect(() => () => onBusyChange?.(false), [onBusyChange]);
    useLayoutEffect(() => {
        const panel = feedback.current;
        if (!panel || (document.activeElement !== document.body && !panel.parentElement?.contains(document.activeElement))) return;
        // Keep the next Tab on the explicit confirmation, not the onboarding footer.
        panel.focus({ preventScroll: true });
        panel.scrollIntoView({ block: "nearest", inline: "nearest" });
    }, [review]);

    async function run(action: Action) {
        if (active.current || (action !== "choose" && !sourceRoot)) return;
        active.current = true;
        setPending(action);
        const params = { sourceRoot, source, category };
        try {
            if (action === "choose") {
                const selected = await client.selectDirectory(sourceRoot || undefined);
                if (!selected) return;
                setSourceRoot(selected);
                setReview(undefined);
            } else if (action === "preview") {
                setReview(undefined);
                const result = await client.importPreview(params);
                if (result.source !== source || result.category !== category || !/^[0-9a-f]{64}$/.test(result.planDigest)) {
                    throw new Error("Invalid import preview");
                }
                setReview({ kind: "preview", preview: result });
            } else if (review?.kind === "preview") {
                const planDigest = review.preview.planDigest;
                const result = await client.importApply({ ...params, planDigest });
                if (result.planDigest !== planDigest || !result.merged || ("templatesConfirmed" in result.merged) !== (category === "templates")) {
                    throw { code: "write_outcome_unknown" };
                }
                let refreshFailed = false;
                if (category === "settings" || category === "theme") {
                    // The write is already confirmed. A failed read must not prompt another import.
                    const snapshot = await client.settingsGet().catch(() => undefined);
                    if (snapshot) onSettingsApplied(snapshot);
                    else refreshFailed = true;
                }
                setReview({ kind: "complete", merged: result.merged, refreshFailed });
            }
        } catch (error) {
            setReview({ kind: "error", action, code: normalizeRequestError(error).code });
        } finally {
            active.current = false;
            setPending(undefined);
        }
    }

    const categories = [
        ...(source === "alcomd3-beta" ? [] : [
            { value: "projects", label: t("Projects") },
            { value: "resources", label: t("Repositories and local packages") },
        ]),
        ...(source === "alcomd3" || source === "vrc-get" ? [] : [
            { value: "settings", label: t("Settings") },
            { value: "theme", label: t("Theme") },
        ]),
        { value: "templates", label: t("Templates") },
    ];

    return <section className={onboarding ? "selective-import" : "selective-import notice-card"}
        aria-labelledby={onboarding ? undefined : titleId}>
        {!onboarding && <h2 id={titleId}>{t("Import existing data")}</h2>}
        <p>{t("Choose an existing data folder. The source application and its data stay in place.")}</p>
        <div className="import-fields">
            <Select label={t("Source application")} value={source} disabled={busy} onChange={(value) => {
                setSource(value as ImportSource);
                setCategory(value === "alcomd3-beta" ? "settings" : "projects");
                setReview(undefined);
            }} options={[
                { value: "alcomd3", label: "ALCOMD3 3.4.0 / 3.5.0" }, { value: "alcomd3-beta", label: "ALCOMD3 2.1.0 Beta" },
                { value: "alcom", label: "ALCOM" }, { value: "vrc-get", label: "vrc-get (ALCOM)" }, { value: "vcc", label: "VCC" },
            ]} />
            <Select label={t("Import category")} value={category} disabled={busy} onChange={(value) => {
                setCategory(value as ImportCategory);
                setReview(undefined);
            }} options={categories} />
        </div>
        <div className="import-folder">
            <Button type="button" variant="tonal" disabled={busy} onClick={() => void run("choose")}>{t("Choose source data folder")}</Button>
            <span title={sourceRoot ? displayPath(sourceRoot) : undefined}>{sourceRoot ? displayPath(sourceRoot) : sourceHint(source, t)}</span>
        </div>
        <Button type="button" variant={preview ? "text" : "filled"} disabled={busy || !sourceRoot} onClick={() => void run("preview")}>
            {pending === "preview" && <ButtonProgress slot="icon" />}
            {pending === "preview" ? t("Reading source data…") : t("Preview import")}
        </Button>
        {preview && <div className="import-review" ref={feedback} tabIndex={-1}>
            <div role="status">
                <p>{!ready ? t("Nothing to import in this category. Try another category or folder.")
                    : preview.category === "settings" || preview.category === "theme"
                        ? t("Importing these preferences changes your current settings.")
                        : t("Review the selected source before importing. Duplicates are skipped and v4 records are preserved.")}</p>
                <PreviewDetails preview={preview} />
            </div>
            {ready && <Button type="button" disabled={busy} onClick={() => void run("apply")}>
                {pending === "apply" && <ButtonProgress slot="icon" />}
                {pending === "apply" ? t("Importing…") : t("Import selected category")}
            </Button>}
        </div>}
        {review?.kind === "complete" && <div className="import-review" role="status" ref={feedback} tabIndex={-1}>
            <strong>{t("Import completed.")}</strong>
            <ResultDetails category={category} merged={review.merged} />
            {review.refreshFailed && <p>{t("Could not reload your preferences. Reopen Settings to see the saved values.")}</p>}
        </div>}
        {review?.kind === "error" && <div className="import-review" role="alert" ref={feedback} tabIndex={-1}>
            <p>{t(errorMessage(review.action, review.code))}</p>
            {review.action === "apply" && <p>{t("Completed steps are kept. Preview again before retrying.")}</p>}
        </div>}
    </section>;
}
