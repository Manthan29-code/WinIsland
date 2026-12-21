import { type PointerEvent, type ReactNode, useEffect, useRef, useState, type WheelEvent } from "react";
import { cn } from "../core/cn";

/**
 * Gallery-style vertical snap container without a visible scrollbar.
 *
 * - Touch / pointer drag or continuous trackpad scroll follows the finger live;
 *   when released, scrolling >= half of `stepHeight` snaps to the next step,
 *   otherwise snaps back—animated smoothly via CSS `transition`.
 * - Discrete mouse-wheel ticks step smoothly by 1 item/row.
 */
export function SnapScroll({
	stepHeight,
	totalSteps,
	visibleSteps = 1,
	viewportHeight,
	index: controlledIndex,
	onIndexChange,
	className,
	children,
}: {
	stepHeight: number;
	totalSteps: number;
	visibleSteps?: number;
	viewportHeight: number;
	index?: number;
	onIndexChange?: (index: number) => void;
	className?: string;
	children: ReactNode;
}) {
	const maxIndex = Math.max(0, totalSteps - visibleSteps);
	const [internalIndex, setInternalIndex] = useState(0);
	const rawIndex = controlledIndex ?? internalIndex;
	const index = Math.min(rawIndex, maxIndex);

	const setIndex = (next: number) => {
		const clamped = Math.max(0, Math.min(maxIndex, next));
		setInternalIndex(clamped);
		onIndexChange?.(clamped);
	};

	useEffect(() => {
		if (rawIndex > maxIndex) {
			setInternalIndex(maxIndex);
			onIndexChange?.(maxIndex);
		}
	}, [rawIndex, maxIndex, onIndexChange]);

	const [dragY, setDragY] = useState(0);
	const [dragging, setDragging] = useState(false);

	const ptr = useRef<{ id: number; startY: number; moved: boolean } | null>(null);
	const suppressClick = useRef(false);
	const wheelAcc = useRef(0);
	const wheelSettle = useRef<number | undefined>(undefined);
	const wheelLockUntil = useRef(0);

	useEffect(() => {
		return () => {
			if (wheelSettle.current !== undefined) window.clearTimeout(wheelSettle.current);
		};
	}, []);

	const resist = (dy: number) => {
		if ((index === 0 && dy > 0) || (index >= maxIndex && dy < 0)) {
			return dy * 0.28;
		}
		return dy;
	};

	const settleFromOffset = (offset: number) => {
		const threshold = stepHeight / 2;
		if (Math.abs(offset) >= threshold) {
			const steps = Math.max(1, Math.round(Math.abs(offset) / stepHeight));
			setIndex(index + (offset < 0 ? steps : -steps));
		}
		setDragging(false);
		setDragY(0);
	};

	const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
		if (maxIndex === 0 || (e.pointerType === "mouse" && e.button !== 0)) return;
		if (wheelSettle.current !== undefined) {
			window.clearTimeout(wheelSettle.current);
			wheelSettle.current = undefined;
		}
		ptr.current = { id: e.pointerId, startY: e.clientY, moved: false };
		suppressClick.current = false;
	};

	const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
		const p = ptr.current;
		if (!p || p.id !== e.pointerId) return;
		const dy = e.clientY - p.startY;
		if (!p.moved) {
			if (Math.abs(dy) < 5) return;
			p.moved = true;
			suppressClick.current = true;
			setDragging(true);
			e.currentTarget.setPointerCapture(e.pointerId);
		}
		setDragY(resist(dy));
	};

	const endPointer = (e: PointerEvent<HTMLDivElement>) => {
		const p = ptr.current;
		if (!p || p.id !== e.pointerId) return;
		ptr.current = null;
		if (!p.moved) return;
		if (e.currentTarget.hasPointerCapture(e.pointerId)) {
			e.currentTarget.releasePointerCapture(e.pointerId);
		}
		settleFromOffset(resist(e.clientY - p.startY));
	};

	const onWheel = (e: WheelEvent<HTMLDivElement>) => {
		if (maxIndex === 0) return;
		e.stopPropagation();
		const now = performance.now();

		// Discrete mouse wheel notch: step cleanly by 1 with smooth CSS transition.
		if (e.deltaMode !== 0 || Math.abs(e.deltaY) >= 48) {
			if (now < wheelLockUntil.current) return;
			wheelLockUntil.current = now + 140;
			wheelAcc.current = 0;
			setDragging(false);
			setDragY(0);
			setIndex(index + (e.deltaY > 0 ? 1 : -1));
			return;
		}

		// Continuous trackpad two-finger scroll: track live offset, snap at >= half height on release.
		wheelAcc.current -= e.deltaY;
		const clampedOffset = resist(wheelAcc.current);
		setDragging(true);
		setDragY(clampedOffset);

		if (wheelSettle.current !== undefined) window.clearTimeout(wheelSettle.current);
		wheelSettle.current = window.setTimeout(() => {
			wheelSettle.current = undefined;
			const finalOffset = resist(wheelAcc.current);
			wheelAcc.current = 0;
			settleFromOffset(finalOffset);
		}, 110);
	};

	const translateY = -index * stepHeight + dragY;

	return (
		<div
			data-scroll
			data-no-drag
			className={cn("relative overflow-hidden select-none touch-none", className)}
			style={{ height: viewportHeight }}
			onPointerDown={onPointerDown}
			onPointerMove={onPointerMove}
			onPointerUp={endPointer}
			onPointerCancel={endPointer}
			onClickCapture={(e) => {
				if (suppressClick.current) {
					suppressClick.current = false;
					e.stopPropagation();
					e.preventDefault();
				}
			}}
			onWheel={onWheel}
		>
			<div
				className="w-full will-change-transform"
				style={{
					transform: `translate3d(0, ${translateY}px, 0)`,
					transition: dragging ? "none" : "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
				}}
			>
				{children}
			</div>
		</div>
	);
}
