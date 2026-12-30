import type { SettingDef } from "../../core/settings";

export type EyeCareSide = "left" | "right";
export type EyeCareSize = "sm" | "md" | "lg";

export const eyecareSideSetting: SettingDef<EyeCareSide> = {
	key: "eyecare.side",
	label: "eyecare.side.label",
	description: "eyecare.side.desc",
	default: "right",
};

export const eyecareSizeSetting: SettingDef<EyeCareSize> = {
	key: "eyecare.size",
	label: "eyecare.size.label",
	description: "eyecare.size.desc",
	default: "md",
};

export const eyecareSettings = {
	sound: {
		key: "eyecare.sound",
		label: "eyecare.sound.label",
		description: "eyecare.sound.desc",
		default: true,
	},
} satisfies Record<string, SettingDef>;
