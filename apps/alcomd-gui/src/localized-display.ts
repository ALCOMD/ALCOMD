const localeRegion = /^([a-z]{2,3}(?:-[a-z]{3}){0,3}|[a-z]{4,8})(-[a-z]{4})?-(?:[a-z]{2}|[0-9]{3})(?=-|$)/;

type DisplayFields<Field extends string> = Partial<Record<Field, string>>;

export function localizedDisplayText<Field extends string>(
    record: DisplayFields<Field> & { localizations?: Record<string, DisplayFields<Field>> },
    field: Field,
    locale: string
): string | undefined {
    const requested = locale.toLowerCase();
    // Replace only the region. Script and other subtags still have to match.
    const regionGroup = requested.replace(localeRegion, "$1$2-*");
    let fallback: { tag: string; text: string } | undefined;
    for (const [audience, values] of Object.entries(record.localizations ?? {})) {
        const text = values[field];
        if (text === undefined) continue;
        const tag = audience.toLowerCase();
        if (tag === requested) return text;
        if (tag.replace(localeRegion, "$1$2-*") === regionGroup && (fallback === undefined || tag < fallback.tag)) {
            fallback = { tag, text };
        }
    }
    return fallback?.text ?? record[field];
}
