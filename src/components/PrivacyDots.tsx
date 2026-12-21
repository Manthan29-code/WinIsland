import { useProvider } from "../core/bridge";
import { cn } from "../core/cn";
import { useT } from "../core/i18n";
import { useSetting } from "../core/settings";
import { PRIVACY_PROVIDER, type PrivacyState } from "../modules/privacy";

const privacyEnabledDef = {
	key: "module.privacy.enabled",
	label: "privacy.title" as const,
	default: true,
};

/** Whether the mic & camera privacy dots are enabled and currently active. */
export function usePrivacyDots() {
	const enabled = useSetting(privacyEnabledDef);
	const privacy = useProvider<PrivacyState>(PRIVACY_PROVIDER);
	return {
		mic: enabled && !!privacy?.mic,
		camera: enabled && !!privacy?.camera,
	};
}

/** Yellow dot: the microphone is in use. */
export function MicDot({ className }: { className?: string }) {
	const t = useT();
	return (
		<span
			title={t("privacy.micActive")}
			className={cn("size-2 shrink-0 rounded-full bg-[#FFD60A] shadow-[0_0_8px_rgba(255,214,10,0.85)]", className)}
		/>
	);
}

/** Red dot: the camera is in use. */
export function CameraDot({ className }: { className?: string }) {
	const t = useT();
	return (
		<span
			title={t("privacy.cameraActive")}
			className={cn("size-2 shrink-0 rounded-full bg-[#FF453A] shadow-[0_0_8px_rgba(255,69,58,0.85)]", className)}
		/>
	);
}

/** The active privacy dots side by side; renders nothing when neither is active. */
export function PrivacyDots({ className }: { className?: string }) {
	const { mic, camera } = usePrivacyDots();
	if (!mic && !camera) return null;
	return (
		<span className={cn("flex items-center gap-1.5", className)}>
			{mic && <MicDot />}
			{camera && <CameraDot />}
		</span>
	);
}
