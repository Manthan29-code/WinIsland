import type { SettingDef } from "../../core/settings";

export const DEFAULT_PILL_SECONDS = 3;
export const MAX_PILL_SECONDS = 300;

/** How long a new notification stays in the pill before it returns to the clock. */
export const notificationPillDuration: SettingDef<number> = {
	key: "module.notifications.pillDurationSec",
	label: "notifications.pillDuration.label",
	description: "notifications.pillDuration.desc",
	default: DEFAULT_PILL_SECONDS,
};

/** A valid whole number of seconds for the pill display time. */
export function pillSeconds(value: unknown) {
	const n = typeof value === "number" ? value : Number(value);
	return Number.isFinite(n) ? Math.min(MAX_PILL_SECONDS, Math.max(1, Math.round(n))) : DEFAULT_PILL_SECONDS;
}
