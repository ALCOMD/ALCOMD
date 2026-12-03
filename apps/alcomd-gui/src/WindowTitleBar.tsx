import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState, useSyncExternalStore, type MouseEvent } from "react";
import { createPortal } from "react-dom";
import appIcon from "../src-tauri/icons/32x32.png";
import { currentDialogSurface, subscribeDialogSurface } from "./dialog-surface";
import { IconButton } from "./Material";
import { useTranslation } from "./i18n";
import "./WindowTitleBar.css";

type WindowFrame = { title: string; maximized: boolean; fullscreen: boolean };

const windowCaptionShapes = {
    minimize: <path d="M3.25 8h9.5" />,
    maximize: <rect x={2.75} y={2.75} width={10.5} height={10.5} rx={1.5} />,
    restore: <>
        <path d="M5.5 2.75h6.25a1.5 1.5 0 0 1 1.5 1.5v6.25" />
        <rect x={2.75} y={5.25} width={8} height={8} rx={1.25} />
    </>,
    close: <path d="M4 4l8 8m0-8-8 8" />,
};

function WindowCaptionIcon({ action }: { action: keyof typeof windowCaptionShapes }) {
    return <svg aria-hidden="true" focusable="false" className="window-caption-icon" viewBox="0 0 16 16"
        fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round">
        {windowCaptionShapes[action]}
    </svg>;
}

export function WindowTitleBar() {
    const { t } = useTranslation();
    const [frame, setFrame] = useState<WindowFrame>();
    const dialog = useSyncExternalStore(subscribeDialogSurface, currentDialogSurface);

    useEffect(() => {
        if (!isTauri()) return;
        const host = getCurrentWindow();
        let active = true;
        let stopResizing: (() => void) | undefined;

        async function watchFrame() {
            if (await host.isDecorated() !== false || !active) return;
            const title = await host.title();
            let requested = 0;
            const refresh = () => {
                const request = ++requested;
                void Promise.all([host.isMaximized(), host.isFullscreen()]).then(([maximized, fullscreen]) => {
                    if (active && request === requested) setFrame({ title, maximized, fullscreen });
                }).catch(reportWindowError);
            };
            const unlisten = await host.onResized(refresh);
            if (!active) {
                unlisten();
                return;
            }
            stopResizing = unlisten;
            refresh();
        }

        void watchFrame().catch(reportWindowError);
        return () => {
            active = false;
            stopResizing?.();
        };
    }, []);

    if (frame === undefined || frame.fullscreen) return null;
    const restore = frame.maximized;
    const sizeLabel = restore ? t("Restore window") : t("Maximize window");
    const minimizeLabel = t("Minimize window");
    const closeLabel = t("Close window");
    const host = getCurrentWindow();
    const toggleMaximize = () => void host.toggleMaximize().catch(reportWindowError);

    const titleBar = <div className="window-title-bar">
        <div className="window-title-bar-drag" data-tauri-drag-region
            onMouseDown={handleSecondPress} onMouseUp={handleSecondPress} onDoubleClick={toggleMaximize}>
            <img src={appIcon} width={16} height={16} alt="" />
            <span>{frame.title}</span>
        </div>
        <div className="window-title-bar-controls" role="group" aria-label={t("Window controls")}>
            <IconButton type="button" label={minimizeLabel} title={minimizeLabel} className="window-title-bar-button"
                onClick={() => void host.minimize().catch(reportWindowError)}>
                <WindowCaptionIcon action="minimize" />
            </IconButton>
            <IconButton type="button" label={sizeLabel} title={sizeLabel} className="window-title-bar-button"
                onClick={toggleMaximize}>
                <WindowCaptionIcon action={restore ? "restore" : "maximize"} />
            </IconButton>
            <IconButton type="button" label={closeLabel} title={closeLabel} className="window-title-bar-button window-title-bar-button--close"
                onClick={() => void host.close().catch(reportWindowError)}>
                <WindowCaptionIcon action="close" />
            </IconButton>
        </div>
    </div>;

    return <div className="window-title-bar-space">
        {dialog ? createPortal(<div className="window-title-bar-overlay"
            popover={typeof HTMLElement.prototype.showPopover === "function" ? "manual" : undefined}
            ref={showTitleBarOverlay}>{titleBar}</div>, dialog) : titleBar}
    </div>;
}

function showTitleBarOverlay(element: HTMLDivElement | null) {
    // Keep the controls in the active modal's focus scope and above its animated surface.
    if (element && typeof element.showPopover === "function" && !element.matches(":popover-open")) element.showPopover();
}

function handleSecondPress(event: MouseEvent<HTMLDivElement>) {
    // Tauri's drag handler checks for a system zoom button on double-click.
    // An undecorated macOS window has none. Use the same action as our button.
    if (event.button === 0 && event.detail === 2) event.stopPropagation();
}

function reportWindowError(error: unknown) {
    console.error("Could not access the desktop window", error);
}
