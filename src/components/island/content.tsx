import type { ReactNode } from "react";
import type { Appearance } from "../../core/appearance";
import { cn } from "../../core/cn";
import { dropPicker } from "../../core/island";
import { type IslandController, LAUNCHER } from "../../core/useIslandController";
import { IdleClock } from "../IdleClock";
import { CameraDot, MicDot, PrivacyDots, usePrivacyDots } from "../PrivacyDots";
import { DropPicker } from "./DropPicker";
import type { Variant } from "./geometry";
import { Launcher } from "./Launcher";
import { Tabs } from "./Tabs";

/**
 * What fills the island in its current mode. `key` changes whenever the
 * content does, so the swap animates.
 */
export function islandContent(ctl: IslandController, look: Appearance, v: Variant): { key: string; node: ReactNode } {
	const { mode, primary, focused } = ctl;
	const windows = look.style === "windows";

	if (mode === "compact" && primary?.view.compact) {
		return {
			key: `compact:${primary.module.id}`,
			node: (
				<div className="flex h-full items-center justify-between gap-2 pr-3 pl-2">
					<div className="flex min-w-0 flex-1 items-center gap-2">{primary.view.compact.left}</div>
					<PrivacyDots className="shrink-0" />
					{primary.view.compact.right && (
						<div className="flex shrink-0 items-center justify-end gap-2">{primary.view.compact.right}</div>
					)}
				</div>
			),
		};
	}

	const picking = dropPicker.get();
	if ((mode === "expanded" || mode === "peek") && (picking || focused || ctl.launcher)) {
		const tabs = mode === "expanded" && (
			<Tabs
				entries={ctl.tabs}
				current={ctl.tab}
				onSelect={ctl.setTab}
				iconsOnly={windows}
				bottom={v.tabsAtBottom}
				transition={v.shellSpring}
				extra={picking || ctl.launcher ? undefined : focused?.view.tabBarExtra}
				pinned={ctl.pinned}
				onPin={ctl.setPinned}
			/>
		);
		const panel = picking ? (
			<DropPicker />
		) : ctl.launcher ? (
			<Launcher entries={ctl.entries} onSelect={ctl.setTab} />
		) : (
			focused?.view.expanded
		);
		const key = picking ? "drop-picker" : ctl.launcher ? `big:${LAUNCHER}` : `big:${focused?.module.id}`;
		return {
			key,
			node: (
				<div
					className={cn(
						"flex h-full flex-col px-5 py-3.5",
						mode === "expanded" && (v.tabsAtBottom ? "pb-2" : "pb-4.5"),
					)}
				>
					{!v.tabsAtBottom && tabs}
					<div className="min-h-0 flex-1">{panel}</div>
					{v.tabsAtBottom && tabs}
				</div>
			),
		};
	}

	// The taskbar has its own clock: at rest the island is just its glyph, a tiny island.
	// While the mic or camera is in use, the dots take its place so they stay visible at rest.
	if (v.docked && (mode === "idle" || mode === "swallowed")) {
		return {
			key: "dock",
			node: <DockedRest />,
		};
	}

	if (windows && look.idleClock && (mode === "idle" || mode === "swallowed")) {
		return { key: "clock", node: <IdleClock /> };
	}

	// Windows Island at rest without the clock: an empty pill (dots only when something is in use).
	if (windows && (mode === "idle" || mode === "swallowed")) {
		return {
			key: "idle",
			node: (
				<div className="flex h-full items-center justify-center">
					<PrivacyDots />
				</div>
			),
		};
	}

	return { key: "idle", node: null };
}

/** Resting taskbar glyph, swapped for the privacy dots while the mic or camera is in use. */
function DockedRest() {
	const { mic, camera } = usePrivacyDots();
	if (mic || camera) {
		return (
			<div className="flex h-full items-center justify-center gap-1.5">
				{mic && <MicDot />}
				{camera && <CameraDot />}
			</div>
		);
	}
	return (
		<div className="grid h-full place-items-center">
			<span className="h-2 w-5 rounded-full bg-white/80 shadow-[0_0_0_1px_rgba(255,255,255,0.12)]" />
		</div>
	);
}
