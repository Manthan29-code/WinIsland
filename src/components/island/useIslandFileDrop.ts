import { useRef } from "react";
import { draggingFiles, dropPicker, dropPoint } from "../../core/island";
import { useFileDrop } from "../../core/useFileDrop";
import type { IslandController } from "../../core/useIslandController";
import { attachFiles } from "../../modules/ask/store";
import { addToShelf } from "../../modules/shelf/actions";
import { addToSkills } from "../../modules/skills/actions";
import { targetAt } from "./DropPicker";

/**
 * Files dragged over the island: the island opens on the two-box picker
 * (Shelf or Library), unless "Ask Claude" is open (then they become
 * attachments). The backend lets files in a little around the island too, so
 * it stays open meanwhile.
 */
export function useIslandFileDrop(ctl: IslandController) {
	const live = useRef(ctl);
	live.current = ctl;
	const asking = () => live.current.mode === "expanded" && live.current.tab === "ask";
	const clearPicker = () => {
		dropPoint.set(null);
		dropPicker.set(false);
	};

	useFileDrop({
		onEnter: (point) => {
			draggingFiles.set(true);
			ctl.keepOpen(true, "files");
			if (asking()) {
				clearPicker();
				ctl.expand();
				return;
			}
			// Keep the remembered tab: expanding without an id leaves it untouched.
			dropPoint.set(point);
			dropPicker.set(true);
			ctl.expand();
		},
		onHover: (point) => {
			if (dropPicker.get()) dropPoint.set(point);
		},
		onLeave: () => {
			draggingFiles.set(false);
			clearPicker();
			ctl.keepOpen(false, "files");
		},
		onDrop: (paths, point) => {
			draggingFiles.set(false);
			const toAsk = asking();
			clearPicker();
			ctl.keepOpen(false, "files");
			if (toAsk) {
				attachFiles(paths);
				return;
			}
			// Resolve synchronously from the drop event's own point, before the picker unmounts.
			const destination = targetAt(point);
			if (destination === "shelf") addToShelf(paths);
			else addToSkills(paths);
			// Internals keep the module id "skills": only the visible name is Library.
			const moduleId = destination === "library" ? "skills" : "shelf";
			ctl.expand(moduleId);
			ctl.peek(moduleId);
		},
	});
}
