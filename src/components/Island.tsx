// Windows Dynamic Island
// Copyright (C) 2026 HeyyCzer <contato@rafaelpereira.me> and contributors
// Original by HeyyCzer - https://github.com/HeyyCzer
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.
// Additional terms under GPLv3 section 7(b) apply: see the NOTICE file.

import { motion } from "motion/react";
import { useEffect, useMemo } from "react";
import { useAppearance } from "../core/appearance";
import { useTauriEvent } from "../core/bridge";
import { cn } from "../core/cn";
import { useSyncLocale } from "../core/i18n";
import { dropPicker, type IslandApi, IslandContext } from "../core/island";
import { setIslandControls } from "../core/plugins/host";
import { useDock } from "../core/useDock";
import { useGlass } from "../core/useGlass";
import { useHitRects } from "../core/useHitRects";
import { useIslandController } from "../core/useIslandController";
import { useIslandDrag } from "../core/useIslandDrag";
import { modules } from "../modules";
import { requestAskFocus } from "../modules/ask/store";
import { requestFindFocus } from "../modules/find/store";
import { AmbientBubbles, SecondaryBubble } from "./island/Bubbles";
import { islandContent } from "./island/content";
import { DROP_PICKER_SIZE } from "./island/DropPicker";
import { GlassProbes } from "./island/GlassProbes";
import { ambientWidth, BUBBLE, BUBBLE_GAP, geometry, shiftY, variantOf } from "./island/geometry";
import { launcherSize } from "./island/Launcher";
import { Rim } from "./island/Rim";
import { Surface } from "./island/Surface";
import { useIslandFileDrop } from "./island/useIslandFileDrop";
import { PluginBackgrounds } from "./plugins/PluginBackgrounds";

export function Island() {
	const ctl = useIslandController(modules);
	const { mode, primary, secondary, focused } = ctl;
	const look = useAppearance();
	const windows = look.style === "windows";
	const dock = useDock();
	const v = variantOf(look, dock);
	useHitRects();
	useGlass(look.glass);
	useSyncLocale();
	useIslandFileDrop(ctl);

	const picking = dropPicker.use();
	const bigSize = picking
		? DROP_PICKER_SIZE
		: ctl.launcher
			? launcherSize(ctl.entries.length)
			: focused?.view.expandedSize;
	const leftAmbientCount = ctl.entries.filter(
		(e) => e.view.ambient && (e.view.ambientSide ?? "left") === "left",
	).length;
	const rightAmbientCount = ctl.entries.filter((e) => e.view.ambient && e.view.ambientSide === "right").length;
	// Keep the pill visible in taskbar/bottom mode (both fixed and collapsible taskbars).
	const shape = geometry(v, look, mode, bigSize, primary);
	const g = shape;
	const big = mode === "expanded" || mode === "peek";
	const hidden = mode === "hidden";
	const swallowed = mode === "swallowed";
	const resting = mode === "compact" || mode === "idle";
	const showSecondary = mode === "compact" && secondary !== undefined && rightAmbientCount === 0;
	const transition = big ? v.expandSpring : v.shellSpring;

	const drag = useIslandDrag({
		width: g.width,
		leftExtra: g.ear + (resting ? ambientWidth(leftAmbientCount) : 0),
		rightExtra: g.ear + (resting ? ambientWidth(rightAmbientCount) : 0) + (showSecondary ? BUBBLE_GAP + BUBBLE : 0),
		canReturn: !big,
		docked: v.docked,
		onDragChange: ctl.lockHover,
	});

	// Global shortcut: the page opens (controller) and its input takes the keyboard.
	useTauriEvent("island://ask", requestAskFocus);
	useTauriEvent("island://find", requestFindFocus);

	const api: IslandApi = useMemo(
		() => ({ mode, tab: ctl.tab, expand: ctl.expand, collapse: ctl.collapse, keepOpen: ctl.keepOpen }),
		[mode, ctl.tab, ctl.expand, ctl.collapse, ctl.keepOpen],
	);

	// What plugins may ask of the island (`island.expand` / `collapse`).
	useEffect(() => {
		setIslandControls({ expand: ctl.expand, collapse: ctl.collapse });
		return () => setIslandControls(null);
	}, [ctl.expand, ctl.collapse]);

	const content = islandContent(ctl, look, v);
	const rim = windows ? <Rim look={look} /> : null;
	// Keep the pill surface opaque at the bottom too so it stays visible on both fixed and collapsible taskbars.
	const flat = false;
	const bubble = { transition: v.shellSpring, rim, flat, onOpen: ctl.expand };

	return (
		<IslandContext.Provider value={api}>
			<PluginBackgrounds />
			{/* At the top it hangs from the edge, centered; at the bottom it stands centered too. */}
			<div
				className={cn("pointer-events-none fixed inset-0 flex justify-center", v.docked ? "items-end" : "items-start")}
			>
				{/* The tray's black hole: the island spins into its own center and comes back out. */}
				<motion.div
					className="pointer-events-none relative flex origin-center justify-center"
					// Spinning away can't be followed by a rectangular cutout.
					{...(swallowed ? { "data-glass-off": true } : {})}
					initial={false}
					animate={swallowed ? { scale: 0, rotate: -200, opacity: 0 } : { scale: 1, rotate: 0, opacity: 1 }}
					transition={
						swallowed
							? { duration: 0.46, ease: [0.55, 0, 1, 0.45] }
							: { duration: 0.56, ease: [0.34, 1.4, 0.64, 1], opacity: { duration: 0.26 } }
					}
				>
					<motion.div
						className={cn(
							"pointer-events-auto relative touch-none transition-[margin] duration-200",
							// Only while dragging: left on, Chromium stops snapping the layer to whole pixels and the text blurs.
							drag.dragging && "cursor-grabbing will-change-transform **:cursor-grabbing",
						)}
						{...(hidden || swallowed ? {} : { "data-hit": true })}
						style={{ ...drag.style, [v.docked ? "marginBottom" : "marginTop"]: v.edge }}
						onPointerDown={drag.onPointerDown}
						onClickCapture={drag.onClickCapture}
						onUpdate={drag.onShellUpdate}
						onWheel={ctl.onWheel}
						initial={false}
						animate={{
							width: g.width,
							height: g.height,
							opacity: hidden ? 0 : 1,
							y: shiftY(v, g, mode),
						}}
						transition={transition}
						onClick={() => (resting || mode === "tucked") && ctl.expand()}
					>
						{/* Concave "ears" that blend the notch into the screen/taskbar edge. */}
						{!windows && (
							<>
								<motion.span
									data-glass="earLeft"
									className={cn(
										"pointer-events-none absolute right-full",
										v.docked
											? "bottom-0 bg-[radial-gradient(circle_at_0_0,transparent_70%,var(--island)_71%)]"
											: "top-0 bg-[radial-gradient(circle_at_0_100%,transparent_70%,var(--island)_71%)]",
									)}
									initial={false}
									animate={{ width: g.ear, height: g.ear }}
									transition={v.shellSpring}
								>
									<GlassProbes />
								</motion.span>
								<motion.span
									data-glass="earRight"
									className={cn(
										"pointer-events-none absolute left-full",
										v.docked
											? "bottom-0 bg-[radial-gradient(circle_at_100%_0,transparent_70%,var(--island)_71%)]"
											: "top-0 bg-[radial-gradient(circle_at_100%_100%,transparent_70%,var(--island)_71%)]",
									)}
									initial={false}
									animate={{ width: g.ear, height: g.ear }}
									transition={v.shellSpring}
								>
									<GlassProbes />
								</motion.span>
							</>
						)}

						<Surface
							g={g}
							big={big}
							flat={flat}
							docked={v.docked}
							alert={mode === "compact" && primary?.module.id === "eyecare"}
							look={look}
							transition={transition}
							contentKey={content.key}
							rim={rim}
							hoverProps={ctl.domHover}
						>
							{content.node}
						</Surface>

						<AmbientBubbles
							entries={ctl.entries}
							side="left"
							visible={resting}
							shrunk={mode === "idle" && !windows}
							{...bubble}
						/>
						<AmbientBubbles
							entries={ctl.entries}
							side="right"
							visible={resting}
							shrunk={mode === "idle" && !windows}
							{...bubble}
						/>
						<SecondaryBubble entry={showSecondary ? secondary : undefined} {...bubble} />
					</motion.div>
				</motion.div>
			</div>
		</IslandContext.Provider>
	);
}
