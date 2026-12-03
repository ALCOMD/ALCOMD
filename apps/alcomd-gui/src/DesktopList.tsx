import { keyboardArrowDownIcon, keyboardArrowUpIcon } from "@alcomd/ui/icons";
import { useCallback, type CSSProperties, type ReactNode } from "react";

import { Button, Icon } from "./Material";
import { ScrollArea } from "./ScrollArea";
import { LoadingState } from "./LoadingState";
import { useTranslation } from "./i18n";

export type DesktopListSortDirection = "ascending" | "descending";

export interface DesktopListColumn {
    key: string;
    header: ReactNode;
    width?: CSSProperties["width"];
    className?: string;
    /** Text and controls never soft-wrap by default; stacked content keeps its explicit lines. */
    cellFlow?: "truncate" | "wrap";
    onSort?(): void;
    sortDirection?: DesktopListSortDirection;
}

export function TableLoading({ label, headers, columns, minWidth = 640, deadline }: { label: string; headers?: readonly string[]; columns?: readonly DesktopListColumn[]; minWidth?: number; deadline?: number }) {
    const { t } = useTranslation();
    return <DesktopList label={label} columns={columns ?? (headers ?? []).map((header, index) => ({ key: String(index), header }))} minWidth={minWidth} rows={[]} emptyMessage={<LoadingState title={t("Loading")} variant="bar" deadline={deadline} />} />;
}

export interface DesktopListRow {
    key: string;
    className?: string;
    cells: ReactNode[];
}

interface DesktopListRowGroup {
    label?: string;
    rows: readonly DesktopListRow[];
}

export function DesktopList({
    className,
    columns,
    emptyMessage,
    label,
    minWidth,
    rows,
    rowGroups,
    sizing = "content"
}: {
    className?: string;
    columns: readonly DesktopListColumn[];
    emptyMessage?: ReactNode;
    label: string;
    minWidth?: number;
    sizing?: "content" | "fixed";
} & ({ rows: readonly DesktopListRow[]; rowGroups?: never } | { rows?: never; rowGroups: readonly DesktopListRowGroup[] })) {
    if (columns.length === 0) throw new Error("DesktopList requires at least one column");
    const groups: readonly DesktopListRowGroup[] = rowGroups ?? [{ rows: rows ?? [] }];
    for (const group of groups) {
        for (const row of group.rows) {
            if (row.cells.length !== columns.length) throw new Error(`DesktopList row ${row.key} does not match its column count`);
        }
    }
    const style = minWidth === undefined ? undefined : { "--desktop-list-min-width": `${minWidth}px` } as CSSProperties;
    const headerRef = useCallback((header: HTMLTableSectionElement | null) => {
        if (header === null) return;
        const viewport = header.closest<HTMLElement>(".desktop-list-viewport");
        if (viewport === null) return;
        const measure = () => viewport.style.setProperty("--desktop-list-header-height", `${header.offsetHeight}px`);
        const observer = new ResizeObserver(measure);
        measure();
        observer.observe(header);
        return () => {
            observer.disconnect();
            viewport.style.removeProperty("--desktop-list-header-height");
        };
    }, []);
    return (
        <ScrollArea className="desktop-list-viewport">
            <div className="desktop-list-content">
                <table
                    aria-label={label}
                    className={["desktop-list", className].filter(Boolean).join(" ")}
                    data-sizing={sizing}
                    style={style}
                >
                    <colgroup>{columns.map((column) => <col key={column.key} style={column.width === undefined ? undefined : { width: column.width }} />)}</colgroup>
                    <thead ref={headerRef}><tr>{columns.map((column) => <DesktopListHeader column={column} key={column.key} />)}</tr></thead>
                    {groups.map((group) => <tbody key={group.label ?? "body"}>
                        {group.label === undefined ? null : <tr className="desktop-list-group-header"><th scope="rowgroup" colSpan={columns.length}>{group.label}</th></tr>}
                        {group.rows.map((row) => <tr className={row.className} key={row.key} data-row-key={row.key}>{row.cells.map((cell, index) => {
                            const column = columns[index];
                            return <td className={column?.className} data-cell-flow={column?.cellFlow ?? "truncate"} key={column?.key}>{cell}</td>;
                        })}</tr>)}
                        {group.rows.length === 0 && emptyMessage !== undefined ? <tr><td className="desktop-list-empty" colSpan={columns.length}>{emptyMessage}</td></tr> : null}
                    </tbody>)}
                </table>
            </div>
        </ScrollArea>
    );
}

function DesktopListHeader({ column }: { column: DesktopListColumn }) {
    const sortable = column.onSort !== undefined;
    return (
        <th
            aria-sort={sortable ? (column.sortDirection ?? "none") : undefined}
            className={column.className}
            data-sort-active={column.sortDirection === undefined ? "false" : "true"}
            data-sortable={sortable ? "true" : "false"}
            scope="col"
        >
            {sortable ? (
                <Button className={`desktop-list-sort${column.sortDirection === undefined ? "" : " desktop-list-sort--active"}`} onClick={column.onSort} type="button" variant="text">
                    <span className="desktop-list-sort-layout">
                        <span aria-hidden="true" className="desktop-list-sort-measure"><span className="desktop-list-sort-measure-icon" /><span>{column.header}</span></span>
                        <span className="desktop-list-sort-content">
                            <span className="desktop-list-sort-icon" data-active={column.sortDirection === undefined ? "false" : "true"}><Icon asset={column.sortDirection === "ascending" ? keyboardArrowUpIcon : keyboardArrowDownIcon} size={20} /></span>
                            <span className="desktop-list-sort-label">{column.header}</span>
                        </span>
                    </span>
                </Button>
            ) : column.header}
        </th>
    );
}
