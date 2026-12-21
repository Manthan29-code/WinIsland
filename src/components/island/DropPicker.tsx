import { DownloadIcon, FoldersIcon } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { cn } from "../../core/cn";
import { useT } from "../../core/i18n";
import { type DropPoint, type DropTarget, dropPoint } from "../../core/island";

const SHELF_CYAN = "#64D2FF";
const LIBRARY_VIOLET = "#BF5AF2";

/** Fixed island shell size while the picker is open (content area 520×96 inside the 20px panel padding). */
export const DROP_PICKER_SIZE = { width: 560, height: 128 };

/**
 * Which box a drop at `point` lands in (island CSS px, like
 * `getBoundingClientRect()`): Library only when the point is inside its live
 * box; Shelf is the default and covers everything else.
 */
export function targetAt(point: DropPoint | null): DropTarget {
	if (!point) return "shelf";
	const boxes = document.querySelectorAll<HTMLElement>('[data-drop-target="library"]');
	// Last match wins in case an exiting picker is still in the DOM during a swap.
	for (let i = boxes.length - 1; i >= 0; i--) {
		const r = boxes[i].getBoundingClientRect();
		if (point.x >= r.left && point.x <= r.right && point.y >= r.top && point.y <= r.bottom) return "library";
	}
	return "shelf";
}

/**
 * Two-box destination picker shown while files are dragged over the island:
 * drop on the Shelf to keep them, or on the Library to store folders.
 */
export function DropPicker() {
	const t = useT();
	const [active, setActive] = useState<DropTarget>("shelf");

	// The boxes move while the island opens and changes size: re-read their
	// live rects every frame so the highlight follows the cursor accurately.
	useEffect(() => {
		let raf = 0;
		const tick = () => {
			const next = targetAt(dropPoint.get());
			setActive((prev) => (prev === next ? prev : next));
			raf = requestAnimationFrame(tick);
		};
		raf = requestAnimationFrame(tick);
		return () => cancelAnimationFrame(raf);
	}, []);

	return (
		<div className="flex h-full items-center gap-2.5">
			<Box
				target="shelf"
				active={active === "shelf"}
				accent={SHELF_CYAN}
				icon={<DownloadIcon size={16} color={SHELF_CYAN} />}
				title={t("shelf.title")}
				hint={t("drop.shelfHint")}
				activeText={t("drop.shelfActive")}
			/>
			<Box
				target="library"
				active={active === "library"}
				accent={LIBRARY_VIOLET}
				icon={<FoldersIcon size={16} color={LIBRARY_VIOLET} />}
				title={t("skills.title")}
				hint={t("drop.libraryHint")}
				activeText={t("drop.libraryActive")}
			/>
		</div>
	);
}

function Box({
	target,
	active,
	accent,
	icon,
	title,
	hint,
	activeText,
}: {
	target: DropTarget;
	active: boolean;
	accent: string;
	icon: ReactNode;
	title: string;
	hint: string;
	activeText: string;
}) {
	return (
		<div
			data-drop-target={target}
			className={cn(
				"flex h-[84px] min-w-0 flex-1 flex-col justify-center gap-1 rounded-[18px] px-4 transition-[background-color,box-shadow,opacity] duration-150",
				active ? "opacity-100" : "opacity-45",
			)}
			style={
				active
					? {
							backgroundColor: `color-mix(in srgb, ${accent} 14%, transparent)`,
							boxShadow: `inset 0 0 0 1.5px color-mix(in srgb, ${accent} 70%, transparent)`,
						}
					: { backgroundColor: "rgba(255,255,255,0.045)", boxShadow: "inset 0 0 0 1px rgba(255,255,255,0.07)" }
			}
		>
			<div className="flex min-w-0 items-center gap-2">
				<span className="flex-none">{icon}</span>
				<span className="truncate text-[14px] font-semibold text-text">{title}</span>
			</div>
			<span className="line-clamp-2 text-[12px]/[1.3] text-text-dim">{active ? activeText : hint}</span>
		</div>
	);
}
