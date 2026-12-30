import { PlayIcon } from "lucide-react";
import { useNow } from "../../ai-agents/common/format";
import type { EyeCareSize } from "../settings";
import { BREAK_MS, type EyeCarePhase, WORK_MS } from "../types";

const SIZE_PX: Record<EyeCareSize, number> = {
	sm: 28,
	md: 32,
	lg: 38,
};

function ringLabel(phase: EyeCarePhase, remainingMs: number) {
	if (phase === "break") {
		return `${Math.max(0, Math.ceil(remainingMs / 1000))}`;
	}
	const mins = Math.max(0, Math.ceil(remainingMs / 60_000));
	return `${mins}m`;
}

/**
 * Circular shrinking-circumference timer bubble for 20-20-20.
 * Shows a Play button until the user starts the timer.
 */
export function EyeCareBubble({
	phase,
	deadline,
	pausedRemaining,
	size,
	onStart,
}: {
	phase: EyeCarePhase;
	deadline: number | null;
	pausedRemaining: number | null;
	size: EyeCareSize;
	onStart: () => void;
}) {
	const running = (phase === "work" || phase === "break") && deadline != null;
	const now = useNow(phase === "break" ? 250 : 5000, running);

	const px = SIZE_PX[size];
	const stroke = size === "lg" ? 3 : 2.5;
	const r = (px - stroke * 2) / 2;
	const circumference = 2 * Math.PI * r;

	const totalMs = phase === "break" ? BREAK_MS : WORK_MS;
	const remainingMs =
		running && deadline != null
			? Math.max(0, deadline - now)
			: pausedRemaining != null
				? pausedRemaining
				: totalMs;
	const progress = Math.min(1, Math.max(0, remainingMs / totalMs));
	const dashOffset = circumference * (1 - progress);

	const isBreak = phase === "break";
	const ringColor = isBreak ? "#FF3B30" : "#38BDF8";

	if (phase === "idle" || pausedRemaining != null) {
		return (
			<span
				role="button"
				tabIndex={0}
				aria-label="Start 20-20-20 timer"
				onClick={(e) => {
					e.stopPropagation();
					onStart();
				}}
				onKeyDown={(e) => {
					if (e.key === "Enter" || e.key === " ") {
						e.preventDefault();
						e.stopPropagation();
						onStart();
					}
				}}
				className="relative grid place-items-center rounded-full text-sky-400 transition-transform hover:scale-105"
				style={{ width: px, height: px }}
			>
				<svg width={px} height={px} className="-rotate-90">
					<circle
						cx={px / 2}
						cy={px / 2}
						r={r}
						fill="none"
						stroke="rgba(56, 189, 248, 0.25)"
						strokeWidth={stroke}
					/>
					{pausedRemaining != null && (
						<circle
							cx={px / 2}
							cy={px / 2}
							r={r}
							fill="none"
							stroke="#38BDF8"
							strokeWidth={stroke}
							strokeLinecap="round"
							strokeDasharray={circumference}
							strokeDashoffset={dashOffset}
						/>
					)}
				</svg>
				<PlayIcon
					size={Math.round(px * 0.42)}
					fill="currentColor"
					className="absolute translate-x-[1px] text-sky-400"
				/>
			</span>
		);
	}

	return (
		<span
			className="relative grid place-items-center rounded-full tabular-nums"
			style={{ width: px, height: px }}
		>
			<svg width={px} height={px} className="-rotate-90">
				<circle
					cx={px / 2}
					cy={px / 2}
					r={r}
					fill="none"
					stroke={isBreak ? "rgba(255, 59, 48, 0.24)" : "rgba(56, 189, 248, 0.2)"}
					strokeWidth={stroke}
				/>
				<circle
					cx={px / 2}
					cy={px / 2}
					r={r}
					fill="none"
					stroke={ringColor}
					strokeWidth={stroke}
					strokeLinecap="round"
					strokeDasharray={circumference}
					strokeDashoffset={dashOffset}
					style={{ transition: "stroke-dashoffset 0.3s linear" }}
				/>
			</svg>
			<span
				className="absolute font-bold tracking-tight"
				style={{
					fontSize: size === "sm" ? 9 : size === "lg" ? 12 : 10,
					color: isBreak ? "#FF453A" : "#E0F2FE",
				}}
			>
				{ringLabel(phase, remainingMs)}
			</span>
		</span>
	);
}
