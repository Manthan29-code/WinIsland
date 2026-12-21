/**
 * VS Code / GitHub Copilot Chat agent.
 * Backend: `src-tauri/src/providers/copilot.rs`.
 */
import { providerAction } from "../../../core/bridge";
import type { AgentDefinition } from "../common/types";
import { CopilotIcon } from "./CopilotIcon";
import { CopilotSettings } from "./CopilotSettings";
import { PROVIDER, useCopilot } from "./useCopilot";

export const copilotAgent: AgentDefinition = {
	id: "copilot",
	name: "VS Code",
	color: "#38BDF8",
	Icon: CopilotIcon,
	useAgent: useCopilot,
	usageUrl: "https://github.com/settings/copilot",
	openSession: (session) => {
		if (session.hwnd) providerAction(PROVIDER, "focusWindow", session.hwnd);
		else if (session.cwd) providerAction(PROVIDER, "openProject", session.cwd);
	},
	SettingsSection: CopilotSettings,
};
