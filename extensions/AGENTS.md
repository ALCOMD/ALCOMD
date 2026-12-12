# Extension-specific instructions

- Follow the [native extension plan](../docs/exec-plans/native-extension-system.md) and its [v1 contracts](../docs/exec-plans/native-extension-contract-review.md).
- A package may provide only intrinsic resources or run a separate native backend as the current user. Never load extension libraries into Core. There are no extension permissions, grant records, or privileged first-party entry points.
- Use public application methods for managed work. Keep self-reported external effects separate from Core receipts. Never write the Core database.
- Each GUI renders semantic pages inside its main window. Do not ship web pages, GUI scripts, child WebViews or private GUI commands.
- Extension IDs use reverse-DNS notation and never include the current brand generation.
