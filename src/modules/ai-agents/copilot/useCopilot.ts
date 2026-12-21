import { useCallback } from "react";
import { providerAction, useProvider } from "../../../core/bridge";
import type { AgentSnapshot, AgentStatus, UsageLimit } from "../common/types";

/** Mirrors the state published by `src-tauri/src/providers/copilot.rs`. */
export interface CopilotState {
	available: boolean;
	sessions: {
		id: string;
		project: string;
		cwd: string | null;
		hwnd?: number | null;
		status: Exclude<AgentStatus, "limitsReset">;
		turnStartedAt: number | null;
		finishedAt: number | null;
		lastEventAt: number;
		model: string | null;
		summary: string | null;
		prompt: string | null;
	}[];
	limits: UsageLimit[];
	hasAuth: boolean;
	model: string | null;
	responsesToday: number;
	usage: { daily: { date: string; tokens: number; responses: number }[]; last5hTokens: number };
	vscodeFound?: boolean;
	storageFound?: boolean;
}

export const PROVIDER = "copilot";

export function useCopilot(): AgentSnapshot {
	const state = useProvider<CopilotState>(PROVIDER);
	const refreshLimits = useCallback(() => {
		providerAction(PROVIDER, "refreshLimits");
	}, []);

	if (!state?.available) return { available: false, sessions: [], limits: [] };

	return {
		available: true,
		hideTokens: true,
		model: state.model,
		refreshLimits,
		limits: state.limits,
		hideLimitsWhenEmpty: true,
		usage: state.usage,
		sessions: state.sessions.map((s) => ({
			id: s.id,
			title: s.project,
			status: s.status,
			turnStartedAt: s.turnStartedAt,
			finishedAt: s.finishedAt,
			lastEventAt: s.lastEventAt,
			model: s.model,
			summary: s.summary,
			prompt: s.prompt,
			cwd: s.cwd,
			hwnd: s.hwnd,
		})),
	};
}
