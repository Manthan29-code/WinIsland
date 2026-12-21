import { useProvider } from "../../../core/bridge";
import { useT } from "../../../core/i18n";
import type { AgentSnapshot, AgentStatus, UsageHistory, UsageLimit } from "../common/types";

/** Mirrors the state published by `src-tauri/src/providers/antigravity.rs`. */
export interface AntigravityState {
	available: boolean;
	/** The exe in use (the setting, else `defaultExe`). */
	exe: string;
	defaultExe: string;
	connected: boolean;
	error: "not-running" | "service-unavailable" | null;
	limits: (UsageLimit & { window: string })[];
	sessions?: {
		id: string;
		project: string;
		cwd: string | null;
		hwnd?: number | null;
		status: Exclude<AgentStatus, "limitsReset">;
		turnStartedAt: number | null;
		finishedAt: number | null;
		lastEventAt: number;
		summary?: string | null;
	}[];
	usage?: UsageHistory;
	sessionsToday?: number;
}

export const PROVIDER = "antigravity";

/** Plan quota from the language server + recent local conversations & 7-day activity. */
export function useAntigravity(): AgentSnapshot {
	const state = useProvider<AntigravityState>(PROVIDER);
	const t = useT();

	if (!state?.available) return { available: false, sessions: [], limits: [] };

	const window = (w: string) =>
		w === "5h"
			? t("antigravity.window.fiveHour")
			: w === "weekly"
				? t("antigravity.window.weekly")
				: t("antigravity.window.quota");

	return {
		available: true,
		hideTokens: true,
		sessions: (state.sessions ?? []).map((s) => ({
			id: s.id,
			title: s.project,
			status: s.status,
			turnStartedAt: s.turnStartedAt,
			finishedAt: s.finishedAt,
			lastEventAt: s.lastEventAt,
			cwd: s.cwd,
			hwnd: s.hwnd,
			summary: s.summary,
		})),
		usage: state.usage,
		limits: state.limits.map((l) => ({ ...l, label: `${l.label} · ${window(l.window)}` })),
		limitsHint: state.error === "service-unavailable" ? t("antigravity.serviceUnavailable") : undefined,
	};
}
