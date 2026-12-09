import type { Page } from "@playwright/test";
import { selectActionMenuItem } from "./material-menu-actions";

export async function openRestoreBackupPicker(page: Page) {
    await selectActionMenuItem(
        page.getByRole("button", { name: "More project creation options", exact: true }),
        page.getByRole("menuitem", { name: "Restore from backup", exact: true }),
    );
    return page.locator("md-dialog[open]").filter({
        has: page.getByRole("heading", { name: "Restore from backup", exact: true }),
    });
}

export async function selectRestoreBackup(page: Page) {
    const picker = await openRestoreBackupPicker(page);
    await picker.getByRole("button", { name: "Select", exact: true }).click();
    await picker.getByRole("button", { name: "Confirm", exact: true }).click();
    return page.getByRole("dialog", { name: "Restore project", exact: true });
}
