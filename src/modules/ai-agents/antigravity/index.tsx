/**
 * Google Antigravity: plan quota read from the app's local language server.
 * Backend: `src-tauri/src/providers/antigravity.rs`.
 */
import { providerAction } from "../../../core/bridge";
import type { AgentDefinition } from "../common/types";
import { AntigravityIcon } from "./AntigravityIcon";
import { AntigravitySettings } from "./AntigravitySettings";
import { PROVIDER, useAntigravity } from "./useAntigravity";

export const antigravityAgent: AgentDefinition = {
	id: "antigravity",
	name: "Antigravity",
	color: "#388BFD",
	Icon: AntigravityIcon,
	useAgent: useAntigravity,
	openSession: (session) => {
		if (session.hwnd) providerAction(PROVIDER, "focusWindow", session.hwnd);
		else if (session.cwd) providerAction(PROVIDER, "launch", session.cwd);
	},
	SettingsSection: AntigravitySettings,
};
