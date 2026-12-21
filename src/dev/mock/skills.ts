import { emitLocal } from "../../core/bridge";
import { defineMock, provider } from "./kit";

type Item = { path: string; name: string; exists: boolean };

const folder = (path: string, exists = true): Item => ({
	path,
	name: path.split(/[\\/]/).filter(Boolean).pop() ?? path,
	exists,
});

const state = provider("skills", {
	items: [
		folder("C:\\Users\\me\\projects\\my-skills\\code-review"),
		folder("C:\\Users\\me\\projects\\my-skills\\design"),
	],
});

const wait = (ms: number) => new Promise<void>((resolve) => window.setTimeout(resolve, ms));

/** Centre of a picker box in island CSS pixels, once the box is rendered. */
function boxCentre(target: "shelf" | "library") {
	const boxes = document.querySelectorAll<HTMLElement>(`[data-drop-target="${target}"]`);
	const box = boxes[boxes.length - 1];
	if (!box) return null;
	const r = box.getBoundingClientRect();
	return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
}

/** Opens the picker and hovers the cursor over `target`'s box, as an OS drag would. */
async function simulateOver(target: "shelf" | "library") {
	emitLocal("island://file-drop", { type: "enter", x: 0, y: 0 });
	let point = { x: 0, y: 0 };
	for (let i = 0; i < 40; i++) {
		await wait(50);
		const centre = boxCentre(target);
		if (centre) {
			point = centre;
			break;
		}
	}
	emitLocal("island://file-drop", { type: "hover", x: point.x, y: point.y });
	return point;
}

/** Browser-only stand-in for an OS file drag: enter → hover over the box → drop. */
async function simulateDrop(target: "shelf" | "library") {
	const point = await simulateOver(target);
	await wait(200);
	const paths =
		target === "library"
			? ["C:\\Users\\me\\projects\\my-skills\\new-folder"]
			: ["C:\\Users\\me\\Downloads\\report.pdf", "C:\\Users\\me\\Pictures"];
	emitLocal("island://file-drop", { type: "drop", paths, x: point.x, y: point.y });
}

export const skills = defineMock({
	label: "Library",
	start: () => state.publish(),
	controls: [
		{ kind: "button", label: "Show picker over Library", run: () => void simulateOver("library") },
		{ kind: "button", label: "Simulate drop on Shelf", run: () => void simulateDrop("shelf") },
		{ kind: "button", label: "Simulate drop on Library", run: () => void simulateDrop("library") },
		{ kind: "button", label: "Simulate drag leave", run: () => emitLocal("island://file-drop", { type: "leave" }) },
		{
			kind: "button",
			label: "Add folder",
			run: () =>
				state.set((s) => ({
					items: [folder(`C:\\Users\\me\\projects\\my-skills\\folder-${s.items.length + 1}`), ...s.items],
				})),
		},
	],
	actions: {
		skills: {
			add: (paths) => {
				const list = Array.isArray(paths) ? (paths as string[]) : [];
				state.set((s) => {
					const items = [...s.items];
					for (const path of list) {
						const i = items.findIndex((item) => item.path.toLowerCase() === path.toLowerCase());
						if (i >= 0) items.splice(i, 1);
						items.unshift(folder(path));
					}
					return { items };
				});
			},
			remove: (path) => state.set((s) => ({ items: s.items.filter((i) => i.path !== path) })),
			clear: () => state.set({ items: [] }),
			copy: () => undefined,
			open: () => undefined,
			reveal: () => undefined,
			drag: () => undefined,
		},
	},
});
