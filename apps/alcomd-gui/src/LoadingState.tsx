import { createContext, useContext, useEffect, useState } from "react";

import { BusyIndicator, Progress } from "./Material";

export const LoadingDeadlineContext = createContext<number | undefined>(undefined);

export function useDelayedPending(pending: boolean, deadline?: number): boolean {
    const [visible, setVisible] = useState(false);
    useEffect(() => {
        if (!pending) {
            setVisible(false);
            return;
        }
        const delay = deadline === undefined ? 160 : Math.min(160, deadline - performance.now());
        if (delay <= 0) {
            setVisible(true);
            return;
        }
        const timer = window.setTimeout(() => setVisible(true), Math.ceil(delay));
        return () => window.clearTimeout(timer);
    }, [pending, deadline]);
    return pending && (visible || (deadline !== undefined && deadline <= performance.now()));
}

/** Keep short reads quiet, while exposing pending state immediately to assistive technology. */
export function LoadingState({ title, detail, variant = "inline", deadline }: { title: string; detail?: string; variant?: "inline" | "bar"; deadline?: number }) {
    const inheritedDeadline = useContext(LoadingDeadlineContext);
    const visible = useDelayedPending(true, deadline ?? inheritedDeadline);

    return (
        <section className={variant === "bar" ? "loading-state loading-state--bar" : "loading-state"} role="status" aria-label={title} aria-live="polite" aria-busy="true">
            <div className="loading-state-indicator" hidden={!visible}>
                {variant === "bar" ? <Progress label={title} /> : <BusyIndicator label={title} />}
                {variant === "bar" ? null : <h2>{title}</h2>}
                {detail === undefined ? null : <p className={variant === "bar" ? "visually-hidden" : undefined}>{detail}</p>}
            </div>
        </section>
    );
}

/** A route fallback sits at the content canvas edge without taking layout space. */
export function PageLoadingState({ title, detail, delayed = false, deadline }: { title: string; detail?: string; delayed?: boolean; deadline?: number }) {
    const inheritedDeadline = useContext(LoadingDeadlineContext);
    const visible = useDelayedPending(delayed, deadline ?? inheritedDeadline);
    return <section className="page-loading-state" role="status" aria-label={title} aria-live="polite" aria-busy="true">
        {!delayed || visible ? <Progress label={title} /> : null}
        <span className="visually-hidden">{title}{detail === undefined ? null : ` ${detail}`}</span>
    </section>;
}
