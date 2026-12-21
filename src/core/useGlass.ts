import { useEffect, useState } from "react";
import { command, isTauri } from "./bridge";
import type { GlassLevel } from "./settings";

const GLASS_TINTS: Record<Exclude<GlassLevel, "off">, string> = {
	subtle: "rgb(0 0 0 / 0.78)",
	moderate: "rgb(0 0 0 / 0.62)",
	strong: "rgb(0 0 0 / 0.45)",
};

/** Asked once: whether translucent glass mode is available. */
let supportCheck: Promise<boolean> | undefined;

export function useGlassSupported() {
	const [supported, setSupported] = useState(!isTauri);
	useEffect(() => {
		if (!isTauri) return;
		supportCheck ??= command<boolean>("glass_supported").catch(() => false);
		let live = true;
		supportCheck.then((ok) => live && setSupported(ok));
		return () => {
			live = false;
		};
	}, []);
	return supported;
}

/**
 * Lightweight alpha translucency for the island surface (no extra Win32/DWM
 * backdrop window and no 60fps IPC geometry loop).
 */
export function useGlass(level: GlassLevel) {
	const supported = useGlassSupported();

	useEffect(() => {
		const root = document.documentElement.style;
		if (supported && level !== "off") {
			root.setProperty("--island", GLASS_TINTS[level]);
			if (isTauri) command("set_glass_level", { level });
		} else {
			root.removeProperty("--island");
			if (isTauri) command("set_glass_shapes", { shapes: [] });
		}
		return () => {
			root.removeProperty("--island");
		};
	}, [supported, level]);
}
