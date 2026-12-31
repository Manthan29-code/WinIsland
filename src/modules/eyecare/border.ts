import type { EyeCarePhase } from "./types";

export interface EyeCareBorderSnapshot {
	phase: EyeCarePhase;
	deadline: number | null;
	pausedRemaining: number | null;
}

let state: EyeCareBorderSnapshot = {
	phase: "idle",
	deadline: null,
	pausedRemaining: null,
};

const listeners = new Set<() => void>();

export function setEyeCareBorder(next: EyeCareBorderSnapshot) {
	if (
		state.phase === next.phase &&
		state.deadline === next.deadline &&
		state.pausedRemaining === next.pausedRemaining
	) {
		return;
	}
	state = next;
	for (const l of listeners) l();
}

export function subscribeEyeCareBorder(listener: () => void) {
	listeners.add(listener);
	return () => listeners.delete(listener);
}

export function getEyeCareBorder() {
	return state;
}
