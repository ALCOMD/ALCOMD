import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useId, useRef, useState } from "react";

import { useTranslation } from "./i18n";
import { Button } from "./Material";

type Action = "status" | "enable" | "remove";
type Status = "unsupported" | "disabled" | "enabled" | "needsRepair" | "conflict";

const statusMessages = {
    disabled: "Enable the alcomd command for this account.",
    enabled: "The alcomd command is available in ~/.local/bin.",
    needsRepair: "The command needs repair. If the AppImage moved, reopen it from its current location.",
    conflict: "An existing file conflicts with CLI integration. ALCOMD preserved it.",
} as const;

const menuMessages = {
    disabled: "Add this AppImage to your applications menu.",
    enabled: "This AppImage is in your applications menu.",
    needsRepair: "Repair the menu entry to launch this AppImage from its current location.",
    conflict: "The menu entry was changed outside ALCOMD. It has been preserved.",
} as const;

export function PortableIntegrationSection({ kind }: { kind: "menu" | "cli" }) {
    const menu = kind === "menu";
    const command = menu ? "gui_portable_menu" : "gui_portable_cli";
    const { t } = useTranslation();
    const titleId = useId();
    const [status, setStatus] = useState<Status>("unsupported");
    const [pending, setPending] = useState(false);
    const [failed, setFailed] = useState(false);
    const acting = useRef(false);

    useEffect(() => {
        if (!isTauri()) return;
        let mounted = true;
        void invoke<Status>(command, { action: "status" }).then((result) => {
            if (mounted) setStatus(result);
        }).catch(() => undefined);
        return () => { mounted = false; };
    }, [command]);

    async function act(action: Exclude<Action, "status">) {
        if (acting.current) return;
        acting.current = true;
        setPending(true);
        setFailed(false);
        try {
            const result = await invoke<Status>(command, { action });
            setStatus(result);
            setFailed(result === "needsRepair");
        } catch {
            setFailed(true);
        } finally {
            acting.current = false;
            setPending(false);
        }
    }

    if (status === "unsupported") return null;
    const primaryAction = status === "enabled" ? "remove" : "enable";
    const removeLabel = menu ? "Remove menu entry" : "Remove CLI command";
    const primaryLabel = status === "enabled" ? removeLabel : status === "needsRepair"
        ? (menu ? "Repair menu entry" : "Repair CLI command")
        : (menu ? "Add to applications menu" : "Enable CLI command");
    const messages = menu ? menuMessages : statusMessages;

    return <section className="notice-card" aria-labelledby={titleId}>
        <h2 id={titleId}>{t(menu ? "Applications menu" : "Command-line integration")}</h2>
        <p role="status">{t(pending ? (menu ? "Updating menu entry…" : "Updating CLI integration…") : messages[status])}</p>
        {failed && <p role="alert">{t(menu ? "Could not update the menu entry. Reopen the AppImage and retry." : "CLI integration could not be changed. Reopen the AppImage and retry.")}</p>}
        {status !== "conflict" && <Button type="button" disabled={pending} onClick={() => void act(primaryAction)}>{t(primaryLabel)}</Button>}
        {status === "needsRepair" && <Button type="button" disabled={pending} onClick={() => void act("remove")}>{t(removeLabel)}</Button>}
    </section>;
}
