/**
 * Zed IDE / Editor agent.
 * Backend: `src-tauri/src/providers/zed.rs`.
 */
import { providerAction } from "../../../core/bridge";
import type { AgentDefinition } from "../common/types";
import { PROVIDER, useZed } from "./useZed";
import { ZedIcon } from "./ZedIcon";
import { ZedSettings } from "./ZedSettings";

export const zedAgent: AgentDefinition = {
	id: "zed",
	name: "Zed",
	color: "#60A5FA",
	Icon: ZedIcon,
	useAgent: useZed,
	openSession: (session) => {
		if (session.hwnd) providerAction(PROVIDER, "focusWindow", session.hwnd);
		else if (session.cwd) providerAction(PROVIDER, "openProject", session.cwd);
	},
	SettingsSection: ZedSettings,
};
