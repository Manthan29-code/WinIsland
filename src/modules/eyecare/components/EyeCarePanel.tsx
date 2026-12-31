import { EyeIcon, PauseIcon, PlayIcon, RotateCcwIcon, SkipForwardIcon } from "lucide-react";
import { useT } from "../../../core/i18n";
import { setSetting, useSetting } from "../../../core/settings";
import { useNow } from "../../ai-agents/common/format";
import { type EyeCareSide, type EyeCareSize, eyecareSideSetting, eyecareSizeSetting } from "../settings";
import { BREAK_MS, type EyeCarePhase, WORK_MS } from "../types";

function formatClock(ms: number) {
	const totalSec = Math.max(0, Math.ceil(ms / 1000));
	const m = Math.floor(totalSec / 60);
	const s = String(totalSec % 60).padStart(2, "0");
	return `${m}:${s}`;
}

export function EyeCarePanel({
	phase,
	deadline,
	pausedRemaining,
	onStart,
	onPause,
	onResume,
	onReset,
	onSkip,
}: {
	phase: EyeCarePhase;
	deadline: number | null;
	pausedRemaining: number | null;
	onStart: () => void;
	onPause: () => void;
	onResume: () => void;
	onReset: () => void;
	onSkip: () => void;
}) {
	const t = useT();
	const side = useSetting(eyecareSideSetting);
	const size = useSetting(eyecareSizeSetting);
	const running = (phase === "work" || phase === "break") && deadline != null;
	const now = useNow(500, running);

	const totalMs = phase === "break" ? BREAK_MS : WORK_MS;
	const remainingMs =
		running && deadline != null ? Math.max(0, deadline - now) : pausedRemaining != null ? pausedRemaining : totalMs;
	const progress = Math.min(1, Math.max(0, remainingMs / totalMs));
	const isBreak = phase === "break";

	const ring = 78;
	const stroke = 5;
	const r = (ring - stroke * 2) / 2;
	const c = 2 * Math.PI * r;
	const offset = c * (1 - progress);

	return (
		<div className="flex h-full items-center justify-between gap-4 px-1">
			<div className="flex items-center gap-3.5">
				<div className="relative grid size-[78px] shrink-0 place-items-center">
					<svg width={ring} height={ring} className="-rotate-90">
						<title>20-20-20 timer</title>
						<circle
							cx={ring / 2}
							cy={ring / 2}
							r={r}
							fill="none"
							stroke={isBreak ? "rgba(255, 59, 48, 0.25)" : "rgba(56, 189, 248, 0.18)"}
							strokeWidth={stroke}
						/>
						<circle
							cx={ring / 2}
							cy={ring / 2}
							r={r}
							fill="none"
							stroke={isBreak ? "#FF3B30" : "#38BDF8"}
							strokeWidth={stroke}
							strokeLinecap="round"
							strokeDasharray={c}
							strokeDashoffset={offset}
							style={{ transition: "stroke-dashoffset 0.3s linear" }}
						/>
					</svg>
					<span
						className="absolute text-[15px] font-bold tabular-nums"
						style={{ color: isBreak ? "#FF453A" : "#F0F9FF" }}
					>
						{formatClock(remainingMs)}
					</span>
				</div>

				<div className="min-w-0">
					<div className="flex items-center gap-1.5">
						<EyeIcon size={14} className={isBreak ? "text-[#FF453A]" : "text-sky-400"} />
						<span className={`text-[14px] font-semibold ${isBreak ? "text-[#FF453A]" : "text-text"}`}>
							{isBreak
								? t("eyecare.lookAway")
								: phase === "idle"
									? t("eyecare.ready")
									: pausedRemaining != null
										? t("eyecare.paused")
										: t("eyecare.focusing")}
						</span>
					</div>
					<p className="mt-0.5 text-[12px] text-text-dim">{t("eyecare.ruleDesc")}</p>

					<div className="mt-2.5 flex flex-wrap items-center gap-1.5">
						{phase === "idle" && (
							<button
								type="button"
								onClick={onStart}
								className="inline-flex items-center gap-1.5 rounded-full bg-sky-500/20 px-3 py-1 text-[12px] font-semibold text-sky-300 transition hover:bg-sky-500/30"
							>
								<PlayIcon size={12} fill="currentColor" />
								{t("eyecare.start")}
							</button>
						)}
						{running && (
							<button
								type="button"
								onClick={onPause}
								className="inline-flex items-center gap-1.5 rounded-full bg-white/10 px-3 py-1 text-[12px] font-semibold text-text transition hover:bg-white/16"
							>
								<PauseIcon size={12} />
								{t("eyecare.pause")}
							</button>
						)}
						{pausedRemaining != null && (
							<button
								type="button"
								onClick={onResume}
								className="inline-flex items-center gap-1.5 rounded-full bg-sky-500/20 px-3 py-1 text-[12px] font-semibold text-sky-300 transition hover:bg-sky-500/30"
							>
								<PlayIcon size={12} fill="currentColor" />
								{t("eyecare.resume")}
							</button>
						)}
						{phase !== "idle" && (
							<>
								<button
									type="button"
									onClick={onSkip}
									className="inline-flex items-center gap-1 rounded-full bg-white/8 px-2.5 py-1 text-[12px] text-text-dim transition hover:bg-white/14 hover:text-text"
								>
									<SkipForwardIcon size={12} />
									{isBreak ? t("eyecare.skipBreak") : t("eyecare.testBreak")}
								</button>
								<button
									type="button"
									onClick={onReset}
									className="inline-flex items-center gap-1 rounded-full bg-white/8 px-2.5 py-1 text-[12px] text-text-dim transition hover:bg-white/14 hover:text-text"
								>
									<RotateCcwIcon size={12} />
									{t("eyecare.reset")}
								</button>
							</>
						)}
					</div>
				</div>
			</div>

			<div className="flex shrink-0 flex-col items-end gap-2">
				<div className="flex items-center gap-1 rounded-lg bg-white/6 p-0.5 text-[11px]">
					{(["left", "right"] as EyeCareSide[]).map((opt) => (
						<button
							key={opt}
							type="button"
							onClick={() => setSetting(eyecareSideSetting, opt)}
							className={`rounded-md px-2 py-0.5 capitalize transition ${
								side === opt ? "bg-white/16 font-semibold text-text" : "text-text-dim hover:text-text"
							}`}
						>
							{t(`eyecare.side.${opt}`)}
						</button>
					))}
				</div>
				<div className="flex items-center gap-1 rounded-lg bg-white/6 p-0.5 text-[11px]">
					{(["sm", "md", "lg"] as EyeCareSize[]).map((opt) => (
						<button
							key={opt}
							type="button"
							onClick={() => setSetting(eyecareSizeSetting, opt)}
							className={`rounded-md px-2 py-0.5 uppercase transition ${
								size === opt ? "bg-white/16 font-semibold text-text" : "text-text-dim hover:text-text"
							}`}
						>
							{opt}
						</button>
					))}
				</div>
			</div>
		</div>
	);
}
