import { InfoIcon } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { cn } from "../../../../core/cn";
import { useT } from "../../../../core/i18n";
import { formatAgo, formatElapsed } from "../format";
import type { AgentSessionRef } from "../types";
import { StatusDot, StatusGlyph } from "./StatusGlyph";

/**
 * "Now" list: every recent session across agents, busiest first. With a
 * single agent the rows show only their state (the card above already says
 * which agent it is); the agent icon comes back when several are listed.
 */
export function SessionList({ items, now, showAgent }: { items: AgentSessionRef[]; now: number; showAgent: boolean }) {
	const t = useT();
	const [expandedId, setExpandedId] = useState<string | null>(null);
	if (!items.length) {
		return <div className="py-1.5 text-[12.5px] text-text-faint">{t("agents.noSessions")}</div>;
	}

	return (
		<ul className="min-h-0 flex-1 list-none overflow-y-auto [scrollbar-width:none]" data-scroll>
			<AnimatePresence initial={false}>
				{items.map(({ agent, session }) => {
					const rowKey = `${agent.id}:${session.id}`;
					const running = session.status === "working" || session.status === "waiting";
					const canOpen = Boolean(agent.openSession && (session.cwd || session.hwnd));
					const info = detail(session);
					const open = expandedId === rowKey;
					const time =
						running && session.turnStartedAt
							? formatElapsed(now - session.turnStartedAt)
							: formatAgo(t, session.finishedAt ?? session.lastEventAt, now);
					return (
						<motion.li
							key={rowKey}
							layout
							className="flex flex-col"
							initial={{ opacity: 0, y: -6 }}
							animate={{ opacity: 1, y: 0 }}
							exit={{ opacity: 0, height: 0 }}
							transition={{ type: "spring", stiffness: 400, damping: 32 }}
						>
							<div
								className={cn(
									"flex h-7.5 items-center gap-2.5 text-[13px]",
									canOpen && "cursor-pointer rounded-lg px-1 hover:bg-white/5",
								)}
								title={canOpen ? t("agents.openProject") : undefined}
								onClick={(e) => {
									if (!canOpen || !agent.openSession) return;
									e.stopPropagation();
									agent.openSession(session);
								}}
							>
								{showAgent ? (
									<StatusGlyph agent={agent} status={session.status} size={14} />
								) : (
									<StatusDot status={session.status} color={agent.color} />
								)}
								<span className="font-[650] whitespace-nowrap">{session.title || agent.name}</span>
								<span
									className={cn("min-w-0 flex-1 truncate text-text-dim", session.status === "waiting" && "text-warn")}
									title={info ?? undefined}
								>
									{/* Busy: what it's doing. Otherwise what it was asked, which tells apart sessions of one project. */}
									{running ? session.activity : (session.prompt ?? session.summary ?? session.activity)}
								</span>
								{session.contextPct != null && (
									<span
										className="rounded-full bg-white/7 px-1.5 py-px text-[11px] text-text-faint"
										title={t("agents.contextUsed")}
									>
										{Math.round(session.contextPct)}%
									</span>
								)}
								<span
									className="min-w-14 text-right text-[12px] font-semibold text-text-faint tabular-nums"
									style={{ color: running ? agent.color : undefined }}
								>
									{time}
								</span>
								{(info || session.status) && (
									<button
										type="button"
										aria-expanded={open}
										aria-label="Details"
										onClick={(e) => {
											e.stopPropagation();
											setExpandedId(open ? null : rowKey);
										}}
										className={cn(
											"grid size-5 flex-none cursor-pointer place-items-center rounded-[6px] transition-colors",
											open ? "bg-white/14 text-text" : "text-text-faint hover:bg-white/8 hover:text-text",
										)}
									>
										<InfoIcon size={12} />
									</button>
								)}
							</div>
							{open && (
								<div className="mx-1 mb-1.5 rounded-lg bg-white/5 px-2.5 py-1.5 text-[11.5px] text-text-dim">
									<div className="flex items-center justify-between gap-2 text-text-faint">
										<span className="capitalize">{session.status}</span>
										<span className="tabular-nums">{time}</span>
									</div>
									{info && <p className="mt-0.5 whitespace-pre-wrap text-text-dim">{info}</p>}
								</div>
							)}
						</motion.li>
					);
				})}
			</AnimatePresence>
		</ul>
	);
}

/** Tooltip: the prompt and how the reply started. */
function detail(session: AgentSessionRef["session"]) {
	const parts = [session.prompt && `> ${session.prompt}`, session.summary ?? session.activity].filter(Boolean);
	return parts.length ? parts.join("\n\n") : null;
}
