import { providerAction } from "../../core/bridge";

/** Mirrors `Item` in `src-tauri/src/providers/skills.rs`. */
export interface SkillItem {
	path: string;
	name: string;
	exists: boolean;
}

export interface SkillsState {
	items: SkillItem[];
}

export const SKILLS_PROVIDER = "skills";

export const addToSkills = (paths: string[]) => providerAction(SKILLS_PROVIDER, "add", paths);

export const skillsAction = (action: "remove" | "copy" | "open" | "reveal" | "drag" | "clear", payload?: string) =>
	providerAction(SKILLS_PROVIDER, action, payload);
