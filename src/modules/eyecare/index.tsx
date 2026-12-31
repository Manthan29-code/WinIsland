import { EyeIcon } from "lucide-react";
/**
 * 20-20-20 Eye Care timer: every 20 minutes, look 20 feet away for 20 seconds.
 * Always waits for the user to click Play to start; shows a shrinking
 * circular ring on the left or right of the island, and a red alert pill
 * during the 20-second break.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { useAppearance } from "../../core/appearance";
import { useT } from "../../core/i18n";
import { useSetting } from "../../core/settings";
import type { IslandModule, ModuleView } from "../../core/types";
import { useDock } from "../../core/useDock";
import { useNow } from "../ai-agents/common/format";
import { setEyeCareBorder } from "./border";
import { EyeCareBubble } from "./components/EyeCareBubble";
import { EyeCarePanel } from "./components/EyeCarePanel";
import { EyeCareSettings } from "./components/EyeCareSettings";
import { eyecareSettings, eyecareSideSetting, eyecareSizeSetting } from "./settings";
import { BREAK_MS, type EyeCarePhase, WORK_MS } from "./types";

function playChime(high: boolean) {
	try {
		const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
		const ctx = new AudioCtx();
		const osc = ctx.createOscillator();
		const gain = ctx.createGain();
		osc.type = "sine";
		osc.frequency.setValueAtTime(high ? 880 : 587.33, ctx.currentTime);
		gain.gain.setValueAtTime(0.0001, ctx.currentTime);
		gain.gain.exponentialRampToValueAtTime(0.08, ctx.currentTime + 0.02);
		gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + 0.35);
		osc.connect(gain);
		gain.connect(ctx.destination);
		osc.start();
		osc.stop(ctx.currentTime + 0.36);
	} catch {
		// AudioContext unavailable
	}
}

export const eyecareModule: IslandModule = {
	id: "eyecare",
	title: "eyecare.title",
	settingsIcon: <EyeIcon size={14} />,
	settings: Object.values(eyecareSettings),
	SettingsSection: EyeCareSettings,
	useView(): ModuleView {
		const t = useT();
		const side = useSetting(eyecareSideSetting);
		const size = useSetting(eyecareSizeSetting);
		const sound = useSetting(eyecareSettings.sound);

		const [phase, setPhase] = useState<EyeCarePhase>("idle");
		const [deadline, setDeadline] = useState<number | null>(null);
		const [pausedRemaining, setPausedRemaining] = useState<number | null>(null);
		const [pausedPhase, setPausedPhase] = useState<"work" | "break">("work");
		const [breakKey, setBreakKey] = useState(0);
		const gen = useRef(0);

		const startWork = useCallback(() => {
			gen.current += 1;
			setPhase("work");
			setPausedRemaining(null);
			setDeadline(Date.now() + WORK_MS);
		}, []);

		const startBreak = useCallback(() => {
			gen.current += 1;
			setPhase("break");
			setPausedRemaining(null);
			setDeadline(Date.now() + BREAK_MS);
			setBreakKey((k) => k + 1);
			if (sound) playChime(true);
		}, [sound]);

		useEffect(() => {
			if (!deadline || phase === "idle") return;
			const wait = deadline - Date.now();
			const id = gen.current;
			const fire = () => {
				if (gen.current !== id) return;
				if (phase === "work") {
					startBreak();
				} else {
					if (sound) playChime(false);
					startWork();
				}
			};
			if (wait <= 0) {
				fire();
				return;
			}
			const timer = window.setTimeout(fire, wait);
			return () => window.clearTimeout(timer);
		}, [deadline, phase, sound, startBreak, startWork]);

		const pause = useCallback(() => {
			if (phase === "idle" || !deadline) return;
			gen.current += 1;
			setPausedPhase(phase);
			setPausedRemaining(Math.max(0, deadline - Date.now()));
			setDeadline(null);
		}, [deadline, phase]);

		const resume = useCallback(() => {
			if (pausedRemaining == null) return;
			gen.current += 1;
			setPhase(pausedPhase);
			setDeadline(Date.now() + pausedRemaining);
			setPausedRemaining(null);
		}, [pausedPhase, pausedRemaining]);

		const reset = useCallback(() => {
			gen.current += 1;
			setPhase("idle");
			setDeadline(null);
			setPausedRemaining(null);
		}, []);

		const skip = useCallback(() => {
			if (phase === "break") startWork();
			else startBreak();
		}, [phase, startBreak, startWork]);

		const look = useAppearance();
		const dock = useDock();
		const isNotch = look.style !== "windows" && !dock?.taskbar;

		const isBreak = phase === "break" && deadline != null;
		const now = useNow(500, isBreak);
		const breakSec = deadline ? Math.max(0, Math.ceil((deadline - now) / 1000)) : 20;

		useEffect(() => {
			setEyeCareBorder({ phase, deadline, pausedRemaining });
		}, [phase, deadline, pausedRemaining]);

		useEffect(
			() => () => setEyeCareBorder({ phase: "idle", deadline: null, pausedRemaining: null }),
			[],
		);

		return {
			active: isBreak,
			priority: 45,
			accent: isBreak ? "#FF3B30" : "#38BDF8",
			icon: <EyeIcon size={14} color={isBreak ? "#FF3B30" : "#38BDF8"} />,
			activityKey: isBreak ? `eyecare-break-${breakKey}` : undefined,
			ambientSide: side,
			ambient: isNotch ? undefined : (
				<EyeCareBubble
					phase={phase}
					deadline={deadline}
					pausedRemaining={pausedRemaining}
					size={size}
					onStart={pausedRemaining != null ? resume : startWork}
				/>
			),
			compact: isBreak
				? {
						left: (
							<div className="flex min-w-0 flex-1 items-center gap-2 rounded-full bg-[#FF3B30]/25 px-2.5 py-0.5 ring-1 ring-[#FF3B30]/60">
								<EyeIcon size={16} className="shrink-0 text-[#FF453A]" />
								<span className="truncate text-[14px] font-extrabold tracking-tight text-[#FF453A]">
									{t("eyecare.lookAway")}
								</span>
							</div>
						),
						right: (
							<span className="rounded-full bg-[#FF3B30]/30 px-2 py-0.5 text-[14px] font-extrabold text-[#FF453A] tabular-nums">
								{breakSec}s
							</span>
						),
						width: 340,
					}
				: undefined,
			expanded: (
				<EyeCarePanel
					phase={phase}
					deadline={deadline}
					pausedRemaining={pausedRemaining}
					onStart={startWork}
					onPause={pause}
					onResume={resume}
					onReset={reset}
					onSkip={skip}
				/>
			),
			expandedSize: { width: 560, height: 124 },
		};
	},
};
