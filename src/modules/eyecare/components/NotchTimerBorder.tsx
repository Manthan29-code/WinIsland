import { useSyncExternalStore } from "react";
import type { Geo } from "../../../components/island/geometry";
import { useNow } from "../../ai-agents/common/format";
import { getEyeCareBorder, subscribeEyeCareBorder } from "../border";
import { BREAK_MS, WORK_MS } from "../types";

/** Draws the 20-20-20 countdown as a shrinking border along the Notch outline. */
export function NotchTimerBorder({ g }: { g: Geo }) {
	const { phase, deadline, pausedRemaining } = useSyncExternalStore(
		subscribeEyeCareBorder,
		getEyeCareBorder,
	);
	const running = (phase === "work" || phase === "break") && deadline != null;
	const now = useNow(phase === "break" ? 250 : 5000, running);

	if (phase === "idle" && pausedRemaining == null) return null;

	const totalMs = phase === "break" ? BREAK_MS : WORK_MS;
	const remainingMs =
		running && deadline != null
			? Math.max(0, deadline - now)
			: pausedRemaining != null
				? pausedRemaining
				: totalMs;
	const progress = Math.min(1, Math.max(0, remainingMs / totalMs));

	const isBreak = phase === "break";
	const strokeColor = isBreak ? "#FF3B30" : "#38BDF8";
	const trackColor = isBreak ? "rgba(255, 59, 48, 0.25)" : "rgba(56, 189, 248, 0.22)";

	const s = 2;
	const half = s / 2;
	const w = Math.max(12, g.width);
	const h = Math.max(6, g.height);
	const rx = Math.max(1, Math.min(g.radius, w / 2) - half);
	const x1 = half + rx;
	const x2 = Math.max(x1 + 1, w - half - rx);
	const y = h - half;

	return (
		<svg
			width={w}
			height={h}
			viewBox={`0 0 ${w} ${h}`}
			className="pointer-events-none absolute inset-0"
			style={{ overflow: "visible" }}
		>
			<line
				x1={x1}
				y1={y}
				x2={x2}
				y2={y}
				stroke={trackColor}
				strokeWidth={s}
				strokeLinecap="round"
			/>
			<line
				x1={x1}
				y1={y}
				x2={x2}
				y2={y}
				stroke={strokeColor}
				strokeWidth={s}
				strokeLinecap="round"
				pathLength={1}
				strokeDasharray={1}
				strokeDashoffset={1 - progress}
				style={{ transition: "stroke-dashoffset 0.3s linear" }}
			/>
		</svg>
	);
}
