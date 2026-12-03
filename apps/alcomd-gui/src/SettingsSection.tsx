import { useId, type FocusEventHandler, type ReactNode, type Ref } from "react";

export function SettingsSection({ title, children, actions, sectionRef, onBlur, hidden, className }: {
    title: string;
    children: ReactNode;
    actions?: ReactNode;
    sectionRef?: Ref<HTMLElement>;
    onBlur?: FocusEventHandler<HTMLElement>;
    hidden?: boolean;
    className?: string;
}) {
    const headingId = useId();
    return (
        <section className={className === undefined ? "settings-section" : `settings-section ${className}`} aria-labelledby={headingId} ref={sectionRef} onBlur={onBlur} hidden={hidden}>
            <header className="settings-section-heading"><h2 id={headingId} tabIndex={-1}>{title}</h2>{actions}</header>
            <div className="settings-section-content">{children}</div>
        </section>
    );
}
