import { BotIcon } from "lucide-react";
/**
 * AI Agents module — shows what coding agents are doing.
 *
 * Layout:
 *   common/   agent-agnostic types, formatting and UI (cards, session list…)
 *   claude/   Claude Code integration (one `AgentDefinition`)
 *   codex/    OpenAI Codex integration
 *   antigravity/  Google Antigravity (plan quota only)
 *
 * To support another agent, add a folder exporting an `AgentDefinition` and
 * append it to `agents` below.
 */
import { readSetting, useSetting, useSettings } from "../../core/settings";
import type { IslandModule, ModuleView } from "../../core/types";
import { antigravityAgent } from "./antigravity";
import { claudeAgent } from "./claude";
import { codexAgent } from "./codex";
import { AgentCompactLeft, AgentCompactRight } from "./common/components/AgentCompact";
import {
	AgentsPanel,
	agentPanelKey,
	MAX_SESSION_ROWS,
	useMeasuredPanelHeight,
	usePickedAgent,
} from "./common/components/AgentsPanel";
import { AgentsSettings } from "./common/components/AgentsSettings";
import { useNow } from "./common/format";
import type { AgentDefinition, AgentSessionRef, AgentStatus } from "./common/types";
import { copilotAgent } from "./copilot";
import { agentEnabled, agentSettings } from "./settings";
import { zedAgent } from "./zed";

const agents: AgentDefinition[] = [claudeAgent, codexAgent, antigravityAgent, copilotAgent, zedAgent];

/** How long a finished turn keeps the island's attention. */
const DONE_VISIBLE_MS = 8_000;
const RECENT_MS = 30 * 60_000;
/** Height of the 7-day usage row (used until the open panel has been measured). */
const USAGE_CHART = 74;
/** The permission request card plus the "Now" heading. */
const PERMISSION_PROMPT = 196;
/** The agent tabs, when more than one agent is installed. */
const AGENT_TABS = 34;

const RANK: Record<AgentStatus, number> = { waiting: 0, limitsReset: 1, working: 2, done: 3, idle: 4 };
const PRIORITY: Record<AgentStatus, number> = { waiting: 90, limitsReset: 80, done: 70, working: 60, idle: 0 };

const AGENTS_ACCENT = "#a78bfa";

export const aiAgentsModule: IslandModule = {
	id: "ai-agents",
	title: "agents.title",
	settingsIcon: <BotIcon size={15} />,
	settings: Object.values(agentSettings),
	SettingsSection: () => <AgentsSettings agents={agents} />,
	settingsSectionCards: true,
	useView(): ModuleView {
		const values = useSettings();
		const picked = usePickedAgent();
		const peekOnWaiting = useSetting(agentSettings.peekOnWaiting);
		const peekOnDone = useSetting(agentSettings.peekOnDone);
		const peekOnLimitsReset = useSetting(agentSettings.peekOnLimitsReset);
		const peekOn: Partial<Record<AgentStatus, boolean>> = {
			waiting: peekOnWaiting,
			done: peekOnDone,
			limitsReset: peekOnLimitsReset,
		};

		// Static list → stable hook order.
		// biome-ignore lint/correctness/useHookAtTopLevel: the agent list is static, so the hook order is stable
		const all = agents.map((a) => a.useAgent());
		// Respect per-agent enable toggle; agents not on this computer stay out of sight (Claude is always shown when enabled).
		const shown = agents.flatMap((agent, i) =>
			readSetting(values, agentEnabled(agent.id)) && (i === 0 || all[i].available) ? [{ agent, snapshot: all[i] }] : [],
		);
		const visible = shown.map((s) => s.agent);
		const snapshots = shown.map((s) => s.snapshot);

		const sessions: AgentSessionRef[] = visible
			.flatMap((agent, i) => snapshots[i].sessions.map((session) => ({ agent, session })))
			.sort((a, b) => RANK[a.session.status] - RANK[b.session.status] || b.session.lastEventAt - a.session.lastEventAt);

		const hasDone = sessions.some((s) => s.session.status === "done");
		const now = useNow(1000, hasDone);

		const isHot = ({ agent, session: s }: AgentSessionRef) =>
			agent.id !== "antigravity" &&
			agent.id !== "copilot" &&
			(s.status === "working" ||
				s.status === "waiting" ||
				// Only present while fresh — the agent drops it.
				s.status === "limitsReset" ||
				(s.status === "done" && now - (s.finishedAt ?? 0) < DONE_VISIBLE_MS));

		const hot = sessions.find(isHot);
		const busyCount = sessions.filter((s) => s.session.status === "working" || s.session.status === "waiting").length;
		const recent = sessions
			.filter((s) => s.session.status !== "idle" || now - s.session.lastEventAt < RECENT_MS)
			.slice(0, 12);

		const activeIndex = Math.max(
			0,
			visible.findIndex((a) => a.id === (picked ?? recent[0]?.agent.id)),
		);
		const activeAgent = visible[activeIndex];
		const activeSnapshot = snapshots[activeIndex];
		const activeSessions =
			visible.length > 1 && activeAgent ? recent.filter((s) => s.agent.id === activeAgent.id) : recent;
		const visibleRows = Math.min(Math.max(1, activeSessions.length), MAX_SESSION_ROWS);

		const asking = sessions.some((s) => s.session.permission && s.agent.decide);
		const hideTokens = !!activeSnapshot?.hideTokens;
		const baseHeight = hideTokens ? 124 : 236;
		const panelWidth = hideTokens && activeSessions.length < MAX_SESSION_ROWS ? 460 : 620;

		// The panel measures its own content (card, limits, chart, up to
		// MAX_SESSION_ROWS session rows) and asks for exactly the height it
		// needs, so there is no blank space under the rows. Until it has been
		// measured, fall back to the rough estimate below.
		const panelItems = asking ? recent : activeSessions;
		const panelKey = agentPanelKey(activeAgent, activeSnapshot, panelItems.length, asking, visible.length);
		const measuredHeight = useMeasuredPanelHeight(panelKey);
		const estimatedHeight = asking
			? PERMISSION_PROMPT + visibleRows * 30
			: baseHeight +
				visibleRows * 30 +
				(activeSnapshot?.usage?.daily.length ? USAGE_CHART : 0) +
				(visible.length > 1 ? AGENT_TABS : 0);
		const panelHeight = measuredHeight ?? estimatedHeight;

		return {
			active: !!hot,
			priority: hot ? PRIORITY[hot.session.status] : 0,
			// A permission to answer: opening the island goes straight to it.
			attention: asking,
			hidden: visible.length === 0,
			accent: AGENTS_ACCENT,
			icon: <BotIcon size={16} color={AGENTS_ACCENT} />,
			compact: hot && {
				left: <AgentCompactLeft hot={hot} busyCount={busyCount} />,
				right: <AgentCompactRight hot={hot} />,
				width: 340,
			},
			expanded: <AgentsPanel agents={visible} snapshots={snapshots} sessions={recent} height={panelHeight} />,
			expandedSize: asking ? { width: 620, height: panelHeight } : { width: panelWidth, height: panelHeight },
			// Peek when an agent needs you, just finished or its limits reset (each is a setting).
			activityKey:
				hot && peekOn[hot.session.status]
					? `${hot.agent.id}:${hot.session.id}:${hot.session.status}:${hot.session.finishedAt ?? hot.session.lastEventAt}`
					: undefined,
		};
	},
};
