import { useTauriEvent } from "./bridge";
import type { DropPoint } from "./island";

interface Handlers {
	onEnter: (point: DropPoint) => void;
	onHover: (point: DropPoint) => void;
	onLeave: () => void;
	onDrop: (paths: string[], point: DropPoint) => void;
}

/** Mirrors `DropEvent` in `src-tauri/src/file_drop.rs`. */
type DropEvent =
	| { type: "enter"; x: number; y: number }
	| { type: "hover"; x: number; y: number }
	| { type: "leave" }
	| { type: "drop"; paths: string[]; x: number; y: number };

const point = (e: { x: number; y: number }): DropPoint => ({ x: e.x, y: e.y });

/**
 * Files dragged from Explorer (or any app) onto the island window. The
 * backend has its own drop target (wry's misses the island, see
 * `file_drop.rs`); text, links and the like never get here.
 */
export function useFileDrop(handlers: Handlers) {
	useTauriEvent<DropEvent>("island://file-drop", (e) => {
		if (e.type === "enter") handlers.onEnter(point(e));
		else if (e.type === "hover") handlers.onHover(point(e));
		else if (e.type === "leave") handlers.onLeave();
		else handlers.onDrop(e.paths, point(e));
	});
}
