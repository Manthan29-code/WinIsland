import {
	AppWindowIcon,
	DownloadIcon,
	FileTextIcon,
	FilmIcon,
	FolderOpenIcon,
	LayersIcon,
	ListFilterIcon,
	PinIcon,
	XIcon,
} from "lucide-react";
import { type ReactNode, useState } from "react";
import { TextButton } from "../../components/ui/button";
import { providerAction } from "../../core/bridge";
import { cn } from "../../core/cn";
import { useT } from "../../core/i18n";
import { formatAgo, useNow } from "../ai-agents/common/format";
import {
	DOWNLOADS_CYAN,
	DOWNLOADS_PROVIDER,
	type DownloadCategory,
	type DownloadItem,
	type DownloadsState,
	downloadAction,
} from "./types";

type DownloadFilter = "all" | Exclude<DownloadCategory, "other">;

const FILTERS: { kind: DownloadFilter; icon: ReactNode }[] = [
	{ kind: "all", icon: <LayersIcon size={12} /> },
	{ kind: "exe", icon: <AppWindowIcon size={12} /> },
	{ kind: "docs", icon: <FileTextIcon size={12} /> },
	{ kind: "media", icon: <FilmIcon size={12} /> },
];

function formatSize(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
	if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
	return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function DownloadsPanel({ state }: { state: DownloadsState | undefined }) {
	const t = useT();
	const [filter, setFilter] = useState<DownloadFilter>("all");
	const [filterOpen, setFilterOpen] = useState(false);

	const items = state?.items ?? [];
	const filtered = filter === "all" ? items : items.filter((item) => item.category === filter);
	const showFilters = filterOpen || filter !== "all";

	return (
		<div className="flex h-full flex-col gap-1.5" onClick={(e) => e.stopPropagation()}>
			<div className="flex items-center justify-between gap-2">
				<div className="flex min-w-0 items-center gap-1.5">
					<span className="truncate text-[12px] text-text-dim">
						{items.length ? t("downloads.hint") : t("downloads.empty")}
					</span>
					{items.length > 0 && (
						<button
							type="button"
							title={t("downloads.filter.label")}
							aria-label={t("downloads.filter.label")}
							aria-expanded={showFilters}
							data-no-drag
							onClick={() => {
								if (showFilters) {
									setFilterOpen(false);
									setFilter("all");
								} else {
									setFilterOpen(true);
								}
							}}
							className={cn(
								"grid size-5.5 flex-none cursor-pointer place-items-center rounded-[7px] transition-colors",
								filter !== "all" || filterOpen
									? "bg-[#38BDF8]/18 text-[#38BDF8]"
									: "text-text-dim hover:bg-white/8 hover:text-text",
							)}
						>
							<ListFilterIcon size={13} />
						</button>
					)}
					{items.length > 0 && showFilters && (
						<div className="flex flex-none items-center gap-0.5 rounded-[8px] bg-white/7 p-0.5" data-no-drag>
							{FILTERS.map(({ kind, icon }) => {
								const label = t(`downloads.filter.${kind}`);
								return (
									<button
										key={kind}
										type="button"
										title={label}
										aria-label={label}
										onClick={() => setFilter(kind)}
										className={cn(
											"grid size-5 cursor-pointer place-items-center rounded-[6px] transition-colors",
											filter === kind ? "bg-white/18 text-[#38BDF8]" : "text-text-dim hover:text-text",
										)}
									>
										{icon}
									</button>
								);
							})}
						</div>
					)}
				</div>
				{items.length > 0 && (
					<TextButton onClick={() => providerAction(DOWNLOADS_PROVIDER, "clear")}>{t("downloads.clear")}</TextButton>
				)}
			</div>
			<ul className="min-h-0 flex-1 list-none overflow-y-auto [scrollbar-width:none]" data-scroll>
				{filtered.map((item) => (
					<DownloadRow key={item.id} item={item} />
				))}
				{!items.length && (
					<li className="grid h-full place-items-center text-text-faint">
						<DownloadIcon size={22} />
					</li>
				)}
				{items.length > 0 && !filtered.length && (
					<li className="grid h-full place-items-center text-[12px] text-text-faint">{t("downloads.filter.empty")}</li>
				)}
			</ul>
		</div>
	);
}

function DownloadRow({ item }: { item: DownloadItem }) {
	const t = useT();
	const now = useNow(30_000);
	const parts = [formatSize(item.size), item.browser, formatAgo(t, item.downloadedAt, now)].filter(Boolean);

	return (
		<li
			className="group flex h-12 cursor-pointer items-center gap-2.5 rounded-xl px-2 hover:bg-white/6"
			title={t("downloads.open")}
			data-no-drag
			onClick={() => downloadAction("open", item.id)}
		>
			<span className="grid size-9 flex-none place-items-center rounded-[9px] bg-white/7">
				{item.browserLogo ? (
					<img src={item.browserLogo} alt={item.browser ?? ""} className="size-5 object-contain" draggable={false} />
				) : (
					<DownloadIcon size={15} color={DOWNLOADS_CYAN} />
				)}
			</span>
			<div className="flex min-w-0 flex-1 flex-col gap-px">
				<span className="truncate text-[13px] font-semibold">{item.name}</span>
				<span className="truncate text-[11.5px] text-text-dim">{parts.join(" · ")}</span>
			</div>
			<div className="flex gap-1 opacity-80 group-hover:opacity-100">
				<button
					type="button"
					title={t(item.pinned ? "downloads.unpin" : "downloads.pin")}
					aria-label={t(item.pinned ? "downloads.unpin" : "downloads.pin")}
					aria-pressed={item.pinned}
					onClick={(e) => {
						e.stopPropagation();
						downloadAction("pin", item.id);
					}}
					className={cn(
						"grid size-6.5 cursor-pointer place-items-center rounded-[7px]",
						item.pinned
							? "bg-[#38BDF8]/18 text-[#38BDF8] hover:bg-[#38BDF8]/26"
							: "bg-white/7 text-text-dim hover:bg-white/14 hover:text-text",
					)}
				>
					<PinIcon size={12} />
				</button>
				<button
					type="button"
					title={t("downloads.reveal")}
					aria-label={t("downloads.reveal")}
					onClick={(e) => {
						e.stopPropagation();
						downloadAction("reveal", item.id);
					}}
					className="grid size-6.5 cursor-pointer place-items-center rounded-[7px] bg-white/7 text-text-dim hover:bg-white/14 hover:text-text"
				>
					<FolderOpenIcon size={12} />
				</button>
				<button
					type="button"
					title={t("downloads.remove")}
					aria-label={t("downloads.remove")}
					onClick={(e) => {
						e.stopPropagation();
						downloadAction("remove", item.id);
					}}
					className="hidden size-6.5 cursor-pointer place-items-center rounded-[7px] bg-white/7 text-text-dim group-hover:grid hover:bg-white/14 hover:text-text"
				>
					<XIcon size={12} />
				</button>
			</div>
		</li>
	);
}
