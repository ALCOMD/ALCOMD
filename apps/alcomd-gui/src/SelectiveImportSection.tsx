import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useId, useState } from "react";

import { displayPath } from "./display-path";
import { useTranslation } from "./i18n";
import { Button, Select } from "./Material";

type Source = "alcomd3" | "vrc-get" | "vcc";
type Category = "projects" | "resources" | "templates";
type Preview = { source: Source; category: Category; planDigest: string; [key: string]: string | number };
type Request = {
    sourceRoot: string;
    source: Source;
    category: Category;
    planDigest?: string;
};

async function selectDirectory(currentPath?: string) {
    return invoke<string | null>("gui_select_directory", { currentPath: currentPath ?? null });
}

function validPreview(value: unknown, source: Source, category: Category): value is Preview {
    if (typeof value !== "object" || value === null) return false;
    const result = value as Partial<Preview>;
    return result.source === source && result.category === category &&
        typeof result.planDigest === "string" && /^[0-9a-f]{64}$/.test(result.planDigest);
}

export function SelectiveImportSection({ onBusyChange }: { onBusyChange?(busy: boolean): void }) {
    const { t } = useTranslation();
    const titleId = useId();
    const [sourceRoot, setSourceRoot] = useState("");
    const [source, setSource] = useState<Source>("alcomd3");
    const [category, setCategory] = useState<Category>("projects");
    const [preview, setPreview] = useState<Preview>();
    const [busy, setBusy] = useState(false);
    const [message, setMessage] = useState("");
    useEffect(() => { onBusyChange?.(busy); return () => onBusyChange?.(false); }, [busy, onBusyChange]);
    if (!isTauri()) return null;

    async function choose() {
        const selected = await selectDirectory(sourceRoot);
        if (!selected) return;
        setSourceRoot(selected);
        setPreview(undefined);
        setMessage("");
    }

    async function run(planDigest?: string) {
        if (busy || !sourceRoot) return;
        setBusy(true);
        setMessage("");
        const request: Request = { sourceRoot, source, category };
        if (planDigest) request.planDigest = planDigest;
        try {
            const response = await invoke<{ result: unknown }>("gui_selective_import", { request });
            if (planDigest && typeof response.result === "object" && response.result !== null &&
                "planDigest" in response.result && response.result.planDigest === planDigest) {
                setPreview(undefined);
                setMessage(t("Import completed. Existing v4 records were preserved."));
            } else if (planDigest) {
                throw new Error("invalid import receipt");
            } else if (validPreview(response.result, source, category)) {
                setPreview(response.result);
            } else {
                throw new Error("invalid preview");
            }
        } catch (error) {
            setPreview(undefined);
            const code = String(error);
            setMessage(code.includes("selective_import_invalid_package") ? t("The installed importer could not be verified.")
                : code.includes("selective_import_timeout") ? t("The import took too long. Check the source and preview again.")
                : t("Import could not complete. Check the source data, then preview again."));
        } finally {
            setBusy(false);
        }
    }

    const counts = preview ? Object.entries(preview).filter(([key, value]) =>
        key !== "source" && key !== "category" && key !== "planDigest" && typeof value === "number") : [];

    return <section className="notice-card" aria-labelledby={titleId}>
        <h2 id={titleId}>{t("Import existing data")}</h2>
        <p>{t("Choose an existing data folder. Imported records are added to v4; the source application and its data stay in place.")}</p>
        <div><Button type="button" disabled={busy} onClick={() => void choose()}>{t("Choose source data folder")}</Button>
            {sourceRoot && <span title={sourceRoot}> {displayPath(sourceRoot)}</span>}</div>
        <Select label={t("Source application")} value={source} disabled={busy} onChange={(value) => { setSource(value as Source); setPreview(undefined); }}
            options={[{ value: "alcomd3", label: "ALCOMD3 3.4.0" }, { value: "vrc-get", label: "vrc-get (ALCOM)" }, { value: "vcc", label: "VCC" }]} />
        <Select label={t("Import category")} value={category} disabled={busy} onChange={(value) => { setCategory(value as Category); setPreview(undefined); }}
            options={[{ value: "projects", label: t("Projects") }, { value: "resources", label: t("Repositories and local packages") }, { value: "templates", label: t("Templates") }]} />
        <Button type="button" disabled={busy || !sourceRoot} onClick={() => void run()}>{t("Preview import")}</Button>
        {preview && <div>
            <p>{t("Review the selected source before importing. Duplicates are skipped and v4 records are preserved.")}</p>
            <dl className="detail-grid">{counts.map(([key, value]) => <div key={key}><dt>{t(countLabel(key))}</dt><dd>{value}</dd></div>)}</dl>
            <Button type="button" disabled={busy} onClick={() => void run(preview.planDigest)}>{t("Import selected category")}</Button>
        </div>}
        {message && <p role="status">{message}</p>}
    </section>;
}

function countLabel(key: string): string {
    switch (key) {
        case "projects": return "Projects";
        case "unityInstallations": return "Unity installations";
        case "favoriteProjects": return "Favorite projects";
        case "projectsWithLaunchArguments": return "Projects with launch arguments";
        case "repositories": return "Repositories";
        case "localPackages": return "Local packages";
        case "templates": return "Templates";
        case "archives": return "Template archives";
        case "skippedDerived": return "Templates needing review";
        default: return key;
    }
}
