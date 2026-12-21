import type { SettingDef } from "../../core/settings";

export type ClipRetention = "1d" | "2d" | "4d" | "30d";

export const retentionSetting: SettingDef<ClipRetention> = {
	key: "clipboard.retention",
	label: "clipboard.autoDelete.label",
	description: "clipboard.autoDelete.desc",
	default: "1d",
};

export const clipboardSettings = {
	showOnCopy: {
		key: "clipboard.showOnCopy",
		label: "clipboard.showOnCopy.label",
		description: "clipboard.showOnCopy.desc",
		default: true,
	},
	peekOnScreenshot: {
		key: "clipboard.peekOnScreenshot",
		label: "clipboard.peekOnScreenshot.label",
		description: "clipboard.peekOnScreenshot.desc",
		default: true,
	},
} satisfies Record<string, SettingDef>;
