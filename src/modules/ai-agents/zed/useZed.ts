import { useProvider } from "../../../core/bridge";
import type { AgentSnapshot, AgentStatus, UsageLimit } from "../common/types";

/** Mirrors the state published by `src-tauri/src/providers/zed.rs`. */
export interface ZedState {
	available: boolean;
	zedFound?: boolean;
	storageFound?: boolean;
	exePath?: string | null;
	metadataPath?: string | null;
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
	model: string | null;
	responsesToday: number;
	usage: { daily: { date: string; tokens: number; responses: number }[]; last5hTokens: number };
}

export const PROVIDER = "zed";

export function useZed(): AgentSnapshot {
	const state = useProvider<ZedState>(PROVIDER);

	if (!state?.available) return { available: false, sessions: [], limits: [] };

	return {
		available: true,
		hideTokens: true,
		hideLimitsWhenEmpty: true,
		model: state.model,
		limits: state.limits,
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
