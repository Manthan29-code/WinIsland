import type { SettingDef } from "../../core/settings";

export type DownloadRetention = "1d" | "2d" | "4d" | "30d";

export const downloadRetentionSetting: SettingDef<DownloadRetention> = {
	key: "downloads.retention",
	label: "downloads.autoDelete.label",
	description: "downloads.autoDelete.desc",
	default: "1d",
};

export const downloadSettings = {
	showOnComplete: {
		key: "downloads.showOnComplete",
		label: "downloads.showOnComplete.label",
		description: "downloads.showOnComplete.desc",
		default: true,
	},
} satisfies Record<string, SettingDef>;
