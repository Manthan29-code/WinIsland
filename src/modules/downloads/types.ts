import { providerAction } from "../../core/bridge";

export type DownloadCategory = "exe" | "docs" | "media" | "other";

/** Mirrors `DownloadItem` in `src-tauri/src/providers/downloads.rs`. */
export interface DownloadItem {
	id: number;
	name: string;
	path: string;
	size: number;
	category: DownloadCategory;
	browser: string | null;
	browserLogo: string | null;
	downloadedAt: number;
	pinned: boolean;
	quiet: boolean;
}

export interface DownloadsState {
	items: DownloadItem[];
}

export const DOWNLOADS_PROVIDER = "downloads";
export const DOWNLOADS_CYAN = "#38BDF8";

export const downloadAction = (action: "open" | "reveal" | "pin" | "remove", id: number) =>
	providerAction(DOWNLOADS_PROVIDER, action, id);
