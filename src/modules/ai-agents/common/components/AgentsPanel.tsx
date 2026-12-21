import { type RefObject, useLayoutEffect, useRef, useSyncExternalStore } from "react";
import { SectionLabel } from "../../../../components/ui/text";
import { cn } from "../../../../core/cn";
import { useT } from "../../../../core/i18n";
import { useNow } from "../format";
import type { AgentDefinition, AgentSessionRef, AgentSnapshot } from "../types";
import { AgentCard } from "./AgentCard";
import { PermissionPrompt } from "./PermissionPrompt";
import { SessionList } from "./SessionList";
import { UsageChart } from "./UsageChart";

/** The "Now" list shows at most this many rows; more sessions scroll. */
export const MAX_SESSION_ROWS = 3;
/** Height of one session row (the `h-7.5` row in SessionList). */
const SESSION_ROW = 30;

/**
 * Height of the panel's content: every child at its own height plus the gaps
 * between them. The "Now" section stretches to fill the panel, so it is
 * measured by its contents: its heading, the gap and at most
 * {@link MAX_SESSION_ROWS} rows (longer lists scroll instead of growing the
 * panel). The visible session count is passed in because rows may be added or
 * removed by an animation.
 */
function contentHeight(root: HTMLElement, itemsCount: number): number {
	const gap = Number.parseFloat(getComputedStyle(root).rowGap) || 0;
	const children = Array.from(root.children) as HTMLElement[];
	let total = 0;
	children.forEach((child, i) => {
		if (i > 0) total += gap;
		if (i < children.length - 1) {
			total += outerHeight(child);
			return;
		}
		// The "Now" section: heading, gap, list.
		const sectionGap = Number.parseFloat(getComputedStyle(child).rowGap) || 0;
		const parts = Array.from(child.children) as HTMLElement[];
		parts.forEach((part, j) => {
			if (j > 0) total += sectionGap;
			if (j < parts.length - 1) total += outerHeight(part);
			else if (part.tagName === "UL") total += Math.min(itemsCount, MAX_SESSION_ROWS) * SESSION_ROW;
			else total += part.getBoundingClientRect().height;
		});
	});
	return total;
}

function outerHeight(el: HTMLElement): number {
	const style = getComputedStyle(el);
	return (
		el.getBoundingClientRect().height +
		(Number.parseFloat(style.marginTop) || 0) +
		(Number.parseFloat(style.marginBottom) || 0)
	);
}

/** Everything that can change the panel's natural height (used to drop stale measurements). */
export function agentPanelKey(
	agent: AgentDefinition | undefined,
	snapshot: AgentSnapshot | undefined,
	itemsCount: number,
	asking: boolean,
	agentCount: number,
): string {
	const limits = snapshot?.limits.map((l) => `${l.id}:${l.label}:${l.resetsAt ? 1 : 0}`).join(",") ?? "";
	return [
		agent?.id ?? "",
		agentCount > 1 ? 1 : 0,
		asking ? 1 : 0,
		itemsCount,
		limits,
		snapshot?.setup ? 1 : 0,
		snapshot?.limitsHint ?? "",
		snapshot?.hideLimitsWhenEmpty ? 1 : 0,
		snapshot?.hideTokens ? 1 : 0,
		snapshot?.usage?.daily.length ?? 0,
	].join("|");
}

// The panel's measured natural height. It lives outside React state so the
// module's `useView` can size the island to it even before the panel mounts
// again (the island only renders the open tab's panel).
let panelMeasurement: { key: string; height: number } | null = null;
const panelListeners = new Set<() => void>();
const subscribePanel = (l: () => void) => {
	panelListeners.add(l);
	return () => {
		panelListeners.delete(l);
	};
};
const getPanelMeasurement = () => panelMeasurement;

function publishPanelHeight(key: string, height: number) {
	if (panelMeasurement?.key === key && panelMeasurement.height === height) return;
	panelMeasurement = { key, height };
	for (const l of panelListeners) l();
}

/** Measured height for this content, or undefined until the panel has been measured. */
export function useMeasuredPanelHeight(key: string): number | undefined {
	const measurement = useSyncExternalStore(subscribePanel, getPanelMeasurement);
	return measurement?.key === key ? measurement.height : undefined;
}

/**
 * Reports the height the panel needs to show all of its content without
 * blank space. `height` is the height the island currently gives the panel:
 * whatever it spends outside the content (paddings, tab bars) is constant, so
 * shifting the current height by the content's surplus or shortfall gives the
 * height the panel should ask for next.
 */
function useReportPanelHeight(
	rootRef: RefObject<HTMLDivElement | null>,
	key: string,
	height: number,
	itemsCount: number,
) {
	useLayoutEffect(() => {
		const root = rootRef.current;
		if (!root) return;
		const needed = Math.ceil(height + contentHeight(root, itemsCount) - root.getBoundingClientRect().height);
		publishPanelHeight(key, needed);
	});
}

let pickedAgentId: string | null = null;
const pickedListeners = new Set<() => void>();
const subscribePicked = (l: () => void) => {
	pickedListeners.add(l);
	return () => pickedListeners.delete(l);
};

export function usePickedAgent(): string | null {
	return useSyncExternalStore(subscribePicked, () => pickedAgentId);
}

function setPickedAgent(id: string) {
	pickedAgentId = id;
	for (const l of pickedListeners) l();
}

/** Expanded "AI Agents" dashboard. */
export function AgentsPanel({
	agents,
	snapshots,
	sessions,
	height,
}: {
	agents: AgentDefinition[];
	snapshots: AgentSnapshot[];
	sessions: AgentSessionRef[];
	/** The height the island currently gives the panel (its `expandedSize.height`). */
	height: number;
}) {
	const busy = sessions.some((s) => s.session.status === "working" || s.session.status === "waiting");
	const now = useNow(busy ? 1000 : 30_000);
	const t = useT();
	const asking = sessions.filter((s) => s.session.permission && s.agent.decide);
	// Picked tab, else the agent of the busiest session.
	const picked = usePickedAgent();
	const index = Math.max(
		0,
		agents.findIndex((a) => a.id === (picked ?? sessions[0]?.agent.id)),
	);
	const agent = agents[index];
	const snapshot = snapshots[index];
	const usage = snapshot?.usage;
	const agentSessions = agents.length > 1 ? sessions.filter((s) => s.agent.id === agent?.id) : sessions;
	const items = asking.length ? sessions : agentSessions;
	const rootRef = useRef<HTMLDivElement>(null);
	const sizeKey = agentPanelKey(agent, snapshot, items.length, asking.length > 0, agents.length);
	useReportPanelHeight(rootRef, sizeKey, height, items.length);
	if (!agent) return null;

	// Something to answer: just that, and the sessions.
	if (asking.length) {
		return (
			<div ref={rootRef} className="flex h-full flex-col gap-3">
				{/* biome-ignore lint/style/noNonNullAssertion: asking only holds sessions with a pending permission */}
				<PermissionPrompt key={asking[0].session.permission!.id} item={asking[0]} now={now} more={asking.length - 1} />
				<div className="flex min-h-0 flex-1 flex-col gap-1.5">
					<SectionLabel>{t("agents.now")}</SectionLabel>
					<SessionList items={sessions} now={now} showAgent={agents.length > 1} />
				</div>
			</div>
		);
	}

	return (
		<div ref={rootRef} className="flex h-full flex-col gap-3">
			{agents.length > 1 && (
				<div className="-mb-0.5 flex gap-1.5" role="tablist">
					{agents.map((a) => (
						<button
							type="button"
							key={a.id}
							role="tab"
							aria-selected={a === agent}
							className={cn(
								"inline-flex h-6 cursor-pointer items-center gap-1.5 rounded-full bg-white/5 px-2.5 text-[12px] font-[650] text-text-faint transition-colors duration-150 hover:bg-white/9 hover:text-text-dim",
								a === agent &&
									"bg-[color-mix(in_srgb,var(--agent)_18%,transparent)] text-(--agent) hover:bg-[color-mix(in_srgb,var(--agent)_18%,transparent)] hover:text-(--agent)",
							)}
							style={{ "--agent": a.color } as React.CSSProperties}
							onClick={(e) => {
								e.stopPropagation();
								setPickedAgent(a.id);
							}}
						>
							<a.Icon size={14} />
							{a.name}
						</button>
					))}
				</div>
			)}
			<AgentCard key={agent.id} agent={agent} snapshot={snapshot} now={now} />
			{usage?.daily.length ? <UsageChart usage={usage} color={agent.color} /> : null}
			<div className="flex min-h-0 flex-1 flex-col gap-1.5">
				<SectionLabel>{t("agents.now")}</SectionLabel>
				<SessionList items={agentSessions} now={now} showAgent={agents.length > 1} />
			</div>
		</div>
	);
}
