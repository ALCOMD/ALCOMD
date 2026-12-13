import type { ExtensionContributions as Contributions, ExtensionPlan } from "@alcomd/sdk";
import { useTranslation } from "./i18n";
import { ScrollArea } from "./ScrollArea";

export function runModeLabel({ runMode }: Pick<Contributions, "runMode">) {
    return { resource: "Resources only", on_demand: "On demand", follow_core: "While Core runs", follow_gui: "While a GUI is connected", follow_cli: "While CLI is connected", follow_mcp: "While MCP is connected" }[runMode];
}

function UpdateChanges({ plan }: { plan: ExtensionPlan }) {
    const { t } = useTranslation();
    const review = plan.updateReview;
    if (plan.action !== "update" || !review) return null;
    const fields = [
        [t("Version"), review.previousVersion, plan.version],
        [t("Author"), review.previousAuthor, review.author],
        [t("Run mode"), t(runModeLabel({ runMode: review.previousRunMode })), t(runModeLabel(plan))],
        [t("Installation source"), review.previousSource ?? t("Local file"), plan.installationSource?.url ?? t("Local file")]
    ] as const;
    const changes = ([
        [t("Page IDs"), review.changedPages],
        [t("CLI commands"), review.changedCliCommands],
        [t("MCP tools"), review.changedMcpTools],
        [t("Repository URLs"), review.changedRepositories],
        [t("Template keys"), review.changedTemplates]
    ] as const).filter(([, entries]) => entries.length);
    return <section className="extension-update-changes" aria-label={t("Changes in this update")}>
        <h3>{t("Changes in this update")}</h3>
        <table aria-label={t("Version comparison")}>
            <thead><tr>
                <th scope="col">{t("Property")}</th>
                <th scope="col">{t("Installed")}</th>
                <th scope="col">{t("After update")}</th>
            </tr></thead>
            <tbody>{fields.map(([label, installed, next]) => <tr key={label}>
                <th scope="row">{label}</th>
                <td><bdi>{installed}</bdi></td>
                <td>{installed === next ? <bdi>{next}</bdi> : <strong><bdi>{next}</bdi></strong>}</td>
            </tr>)}</tbody>
        </table>
        {changes.length > 0 && <>
            <h4>{t("Added, removed or modified")}</h4>
            <dl className="dialog-summary">
                {changes.map(([label, entries]) => <div key={label}>
                    <dt>{label}</dt>
                    <dd><ul>{entries.map((entry) => <li key={entry}><code dir="ltr">{entry}</code></li>)}</ul></dd>
                </div>)}
            </dl>
        </>}
    </section>;
}

export function ExtensionContributions({ value }: { value: Contributions }) {
    const { t } = useTranslation();
    const { repositories, templates } = value.resources;
    return <>
        {repositories.length + templates.length === 0 ? null : <section aria-label={t("Resources provided when enabled")}>
            <h3>{t("Resources provided when enabled")}</h3>
            {repositories.length ? <><h4>{t("Repositories")}</h4><ul>{repositories.map((name) => <li key={name}>{name}</li>)}</ul></> : null}
            {templates.length ? <><h4>{t("Templates")}</h4><ul>{templates.map((name) => <li key={name}>{name}</li>)}</ul></> : null}
        </section>}
        {[value.cliCommands, value.mcpTools].map((tools, index) => {
            const heading = t(index === 0 ? "Declared CLI commands" : "Declared MCP tools");
            return !tools.length ? null : <section key={heading} className="extension-tool-preview" aria-label={heading}>
                <h3>{heading}</h3>
                {tools.map((tool) => <details key={tool.name}>
                    <summary>{tool.title} · <code>{tool.name}</code></summary>
                    <p>{tool.description}</p>
                    <h4>{t("Input schema")}</h4><pre>{JSON.stringify(tool.inputSchema, null, 2)}</pre>
                    <h4>{t("Output schema")}</h4><pre>{JSON.stringify(tool.outputSchema, null, 2)}</pre>
                </details>)}
            </section>;
        })}
    </>;
}

export function ExtensionReview({ plan }: { plan: ExtensionPlan }) {
    const { t } = useTranslation();
    return <section className="extension-review">
        <h2><span lang="">{plan.displayName}</span> · {plan.version}</h2>
        {plan.description ? <p>{plan.description}</p> : null}
        {plan.runMode === "resource" ? null : <p className="risk-summary">
            {plan.action === "update"
                ? t("The new version runs native code with the same access as your user account. Update only if you trust its source.")
                : t("This extension runs native code with the same access as your user account. Install only if you trust its source.")}
        </p>}
        <UpdateChanges plan={plan} />
        <dl className="dialog-summary">
            <div><dt>{t("Extension")}</dt><dd><code>{plan.extensionId}</code></dd></div>
            <div><dt>{t("Installation source")}</dt><dd>{plan.installationSource?.url ?? t("Local file")}</dd></div>
            <div><dt>{t("Run mode")}</dt><dd>{t(runModeLabel(plan))} · {t(plan.enable ? "Enabled" : "Disabled")}</dd></div>
            {plan.target ? <div><dt>{t("Platform")}</dt><dd>{plan.target}</dd></div> : null}
            <div><dt>{t("Archive SHA-256")}</dt><dd><code>{plan.archiveDigest}</code></dd></div>
            {plan.previousPackageDigest ? <div><dt>{t("Installed package SHA-256")}</dt><dd><code>{plan.previousPackageDigest}</code></dd></div> : null}
            <div><dt>{t("Package SHA-256")}</dt><dd><code>{plan.packageDigest}</code></dd></div>
            {plan.dataChoice ? <div><dt>{t("Previous data")}</dt><dd>{t(plan.dataChoice === "fresh" ? "Start fresh and keep a copy" : "Reuse existing data")}</dd></div> : null}
            {plan.pages.length > 0 ? <div><dt>{t("Pages")}</dt><dd>{plan.pages.map((page) => page.title).join(" · ")}</dd></div> : null}
        </dl>
        <ExtensionContributions value={plan} />
        {plan.installationTerms ? <section className="extension-install-terms" aria-label={t("Extension terms")}>
            <h3>{plan.installationTerms.title}</h3>
            <ScrollArea className="extension-install-terms-text" tabIndex={0}>{plan.installationTerms.text}</ScrollArea>
        </section> : null}
    </section>;
}
