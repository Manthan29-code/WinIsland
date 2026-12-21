import { useLocale } from "../core/i18n";
import { useNow } from "../modules/ai-agents/common/format";
import { CameraDot, MicDot, usePrivacyDots } from "./PrivacyDots";

/** Time in the resting pill (Windows Island style) with optional mic (left/yellow) & camera (right/red) privacy dots. */
export function IdleClock() {
	const locale = useLocale();
	const now = useNow(5_000);
	const { mic, camera } = usePrivacyDots();
	const time = new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(now);

	return (
		<div className="flex h-full items-center justify-center gap-2 text-[14px] font-[650] tracking-[0.01em] tabular-nums">
			{mic && <MicDot />}
			<span>{time}</span>
			{camera && <CameraDot />}
		</div>
	);
}
