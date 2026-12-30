import { AnimatePresence, motion, type Transition } from "motion/react";
import type { ReactNode } from "react";
import { tv } from "tailwind-variants";
import type { ModuleEntry } from "../../core/types";
import { GlassProbes } from "./GlassProbes";

interface BubbleProps {
	transition: Transition;
	/** The rim drawn around each bubble (Windows Island style). */
	rim: ReactNode;
	/** In the taskbar: flat like its buttons instead of a black disc. */
	flat: boolean;
	onOpen: (moduleId: string) => void;
}

/** Modules with an `ambient` glyph, as bubbles left or right of the resting island. */
export function AmbientBubbles({
	entries,
	side = "left",
	visible,
	shrunk,
	...bubble
}: BubbleProps & { entries: ModuleEntry[]; side?: "left" | "right"; visible: boolean; shrunk: boolean }) {
	const filtered = entries.filter((e) => e.view.ambient && (e.view.ambientSide ?? "left") === side);
	return (
		<div
			className={
				side === "right"
					? "pointer-events-none absolute top-1/2 left-[calc(100%+10px)] flex -translate-y-1/2 flex-row items-center gap-2"
					: "pointer-events-none absolute top-1/2 right-[calc(100%+10px)] flex -translate-y-1/2 flex-row-reverse items-center gap-2"
			}
		>
			<AnimatePresence>
				{visible &&
					filtered.map(({ module, view }) => (
						<Bubble
							key={module.id}
							id={module.id}
							ambient
							from={side === "right" ? -40 : 40}
							scale={shrunk ? 0.84 : 1}
							layout
							{...bubble}
						>
							{view.ambient}
						</Bubble>
					))}
			</AnimatePresence>
		</div>
	);
}

/** The second busiest module, as a bubble right of the compact island. */
export function SecondaryBubble({ entry, ...bubble }: BubbleProps & { entry: ModuleEntry | undefined }) {
	return (
		<AnimatePresence>
			{entry && (
				<Bubble key={entry.module.id} id={entry.module.id} from={-40} {...bubble}>
					{entry.view.icon}
				</Bubble>
			)}
		</AnimatePresence>
	);
}

const bubble = tv({
	base: "absolute top-1/2 left-[calc(100%+10px)] grid min-h-8 min-w-8 -translate-y-1/2 place-items-center rounded-full bg-island shadow-[0_10px_24px_-12px_rgba(0,0,0,0.7)]",
	variants: {
		ambient: { true: "pointer-events-auto relative top-auto left-auto translate-y-0 flex-none origin-center" },
		flat: { true: "rounded-md bg-transparent shadow-none transition-[background-color] duration-200 hover:bg-white/8" },
	},
});

function Bubble({
	id,
	ambient,
	from,
	scale = 1,
	layout,
	transition,
	rim,
	flat,
	onOpen,
	children,
}: BubbleProps & {
	id: string;
	/** In the row of persistent bubbles, rather than placed right of the island. */
	ambient?: boolean;
	/** Horizontal offset it slides in from and out to. */
	from: number;
	scale?: number;
	layout?: boolean;
	children: ReactNode;
}) {
	return (
		<motion.button
			className={bubble({ ambient, flat })}
			data-hit
			data-glass
			// `data-docked`: badges inside move to the top (`in-data-docked:`), as on taskbar buttons.
			{...(flat ? { "data-glass-off": true, "data-docked": true } : {})}
			layout={layout}
			initial={{ opacity: 0, scale: 0.3, x: from }}
			animate={{ opacity: 1, scale, x: 0 }}
			exit={{ opacity: 0, scale: 0.3, x: from }}
			transition={transition}
			onClick={(e) => {
				e.stopPropagation();
				onOpen(id);
			}}
		>
			{children}
			{!flat && rim}
			<GlassProbes />
		</motion.button>
	);
}
