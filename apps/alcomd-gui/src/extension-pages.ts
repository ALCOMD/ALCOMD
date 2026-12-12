import type { ExtensionPage, ExtensionPageResult, ExtensionPageSession, PageNode } from "@alcomd/sdk";

const components = new Set<PageNode["type"]>(["section", "form", "text", "error", "button", "input", "checkbox", "file", "table", "detail", "progress"]);

export function supportsPage(page: ExtensionPage) {
    return page.components.every((type) => components.has(type as PageNode["type"]));
}

function valid(value: unknown): asserts value {
    if (!value) throw { code: "extension_page_invalid" };
}

const text = (value: unknown) => typeof value === "string";
const label = (value: unknown) => text(value) && value.trim().length > 0;

// Build the form state only after checking that the reply belongs to this route and session.
export function acceptPage(result: ExtensionPageResult, scope: Omit<ExtensionPageSession, "sessionId"> & { sessionId?: string }, minimumRevision: number) {
    valid(result && result.extensionId === scope.extensionId && result.pageId === scope.pageId
        && label(result.sessionId) && (!scope.sessionId || result.sessionId === scope.sessionId)
        && Number.isSafeInteger(result.revision) && result.revision >= minimumRevision);
    const ids = new Set<string>();
    const fields = new Map<string, string | boolean>();
    const required = new Set<string>();

    function visit(nodes: PageNode[], depth: number) {
        valid(Array.isArray(nodes) && depth <= 32);
        for (const node of nodes) {
            valid(node && label(node.id) && !ids.has(node.id));
            ids.add(node.id);
            if ("label" in node) valid(label(node.label));
            switch (node.type) {
                case "section":
                    valid(label(node.title));
                    visit(node.children, depth + 1);
                    break;
                case "form": visit(node.children, depth + 1); break;
                case "text": case "error": valid(text(node.text)); break;
                case "button": valid(label(node.label) && label(node.action) && (node.disabled === undefined || typeof node.disabled === "boolean")); break;
                case "input": case "file":
                    valid(label(node.label) && text(node.value));
                    if (node.type === "input") {
                        valid(node.required === undefined || typeof node.required === "boolean");
                        if (node.required) required.add(node.id);
                    } else valid(node.extensions === undefined || (Array.isArray(node.extensions) && node.extensions.every(label)));
                    fields.set(node.id, node.value);
                    break;
                case "checkbox":
                    valid(label(node.label) && typeof node.checked === "boolean");
                    fields.set(node.id, node.checked);
                    break;
                case "detail": valid(label(node.label) && text(node.value)); break;
                case "progress": valid(label(node.label) && (node.value === undefined || (Number.isFinite(node.value) && node.value >= 0 && node.value <= 1))); break;
                case "table":
                    valid(Array.isArray(node.columns) && node.columns.length > 0 && node.columns.every(label)
                        && Array.isArray(node.rows) && node.rows.every((row) => Array.isArray(row) && row.length === node.columns.length && row.every(text))
                        && (node.previousAction === undefined || label(node.previousAction)) && (node.nextAction === undefined || label(node.nextAction)));
                    break;
                default: throw { code: "extension_page_invalid" };
            }
        }
    }
    visit(result.nodes, 0);
    return { result, fields, required };
}
