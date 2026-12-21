import { motion } from "motion/react";
import type { CSSProperties } from "react";
import { useT } from "../../core/i18n";
import type { ModuleEntry } from "../../core/types";
import { SnapScroll } from "../SnapScroll";

/** Launcher grid: 4 tiles per row, at most 2 visible rows at a time, with vertical snap-scrolling. */
const LAUNCHER_COLS = 4;
const MAX_VISIBLE_ROWS = 2;
const TILE_H = 62;
const TILE_GAP = 8;
const ROW_STEP = TILE_H + TILE_GAP;

export function launcherSize(count: number) {
	const totalRows = Math.max(1, Math.ceil(count / LAUNCHER_COLS));
	const visibleRows = Math.min(MAX_VISIBLE_ROWS, totalRows);
	return { width: 560, height: 32 + visibleRows * TILE_H + (visibleRows - 1) * TILE_GAP };
}

/** Every enabled module as a 4-column grid (2 rows visible, snap-scrollable without scrollbar). */
export function Launcher({ entries, onSelect }: { entries: ModuleEntry[]; onSelect: (id: string) => void }) {
	const t = useT();
	const totalRows = Math.max(1, Math.ceil(entries.length / LAUNCHER_COLS));
	const visibleRows = Math.min(MAX_VISIBLE_ROWS, totalRows);
	const viewportHeight = visibleRows * TILE_H + (visibleRows - 1) * TILE_GAP;

	return (
		<SnapScroll stepHeight={ROW_STEP} totalSteps={totalRows} visibleSteps={visibleRows} viewportHeight={viewportHeight}>
			<div
				className="grid"
				style={{ gridTemplateColumns: `repeat(${LAUNCHER_COLS}, 1fr)`, gridAutoRows: TILE_H, gap: TILE_GAP }}
			>
				{entries.map(({ module, view }, i) => (
					<motion.button
						key={module.id}
						className="relative flex min-w-0 flex-col items-center justify-center gap-1.5 rounded-2xl bg-white/5 px-2 text-text-dim shadow-[inset_0_0_0_1px_rgba(255,255,255,0.05)] transition-[background,color,box-shadow] duration-200 hover:bg-white/10 hover:text-text hover:shadow-[inset_0_0_0_1.5px_color-mix(in_srgb,var(--tab-accent)_55%,transparent)]"
						style={{ "--tab-accent": view.accent ?? "#fff" } as CSSProperties}
						initial={{ opacity: 0, scale: 0.92 }}
						animate={{ opacity: 1, scale: 1 }}
						transition={{ delay: 0.03 * i, type: "spring", stiffness: 420, damping: 28 }}
						onClick={(e) => {
							e.stopPropagation();
							onSelect(module.id);
						}}
					>
						<span className="grid h-5 place-items-center">{view.icon}</span>
						<span className="max-w-full truncate text-[11.5px] font-semibold">{t(module.title)}</span>
						{view.active && <span className="absolute top-2.25 right-2.25 size-1.25 rounded-full bg-ok" />}
					</motion.button>
				))}
			</div>
		</SnapScroll>
	);
}
