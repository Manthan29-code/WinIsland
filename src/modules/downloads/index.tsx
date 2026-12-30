import { DownloadIcon } from "lucide-react";
import { useEffect, useState } from "react";
import { Block, Desc, Divider, Row } from "../../components/ui/card";
import { Segmented } from "../../components/ui/form";
import { useProvider } from "../../core/bridge";
import { useT } from "../../core/i18n";
import { setSetting, useSetting } from "../../core/settings";
import type { IslandModule, ModuleView } from "../../core/types";
import { DownloadsPanel } from "./DownloadsPanel";
import { type DownloadRetention, downloadRetentionSetting, downloadSettings } from "./settings";
import { DOWNLOADS_CYAN, DOWNLOADS_PROVIDER, type DownloadsState } from "./types";

const FLASH_MS = 5000;
const ROW = 48;
const MAX_ROWS = 4;

function DownloadsSettings() {
	const t = useT();
	const retention = useSetting(downloadRetentionSetting);
	const options: { value: DownloadRetention; label: string }[] = [
		{ value: "1d", label: t("downloads.autoDelete.day1") },
		{ value: "2d", label: t("downloads.autoDelete.day2") },
		{ value: "4d", label: t("downloads.autoDelete.day4") },
		{ value: "30d", label: t("downloads.autoDelete.month1") },
	];

	return (
		<>
			<Row label={t("downloads.autoDelete.label")} desc={t("downloads.autoDelete.desc")}>
				<Segmented options={options} value={retention} onChange={(v) => setSetting(downloadRetentionSetting, v)} />
			</Row>
			<Divider />
			<Block className="pt-3">
				<Desc>{t("downloads.privacy")}</Desc>
			</Block>
		</>
	);
}

export const downloadsModule: IslandModule = {
	id: "downloads",
	title: "downloads.title",
	settingsIcon: <DownloadIcon size={14} />,
	settings: Object.values(downloadSettings),
	SettingsSection: DownloadsSettings,
	useView(): ModuleView {
		const state = useProvider<DownloadsState>(DOWNLOADS_PROVIDER);
		const showOnComplete = useSetting(downloadSettings.showOnComplete);
		const items = state?.items ?? [];
		const latest = items[0];
		const latestId = latest?.id;
		const latestAt = latest?.downloadedAt ?? 0;
		const latestQuiet = latest?.quiet ?? true;
		const [now, setNow] = useState(() => Date.now());

		useEffect(() => {
			if (latestId === undefined || latestQuiet) return;
			const current = Date.now();
			setNow(current);
			const remaining = Math.min(FLASH_MS, latestAt + FLASH_MS - current);
			if (remaining <= 0) return;
			const timer = window.setTimeout(() => setNow(Date.now()), remaining + 30);
			return () => window.clearTimeout(timer);
		}, [latestId, latestAt, latestQuiet]);

		const flashing = showOnComplete && latestId !== undefined && !latestQuiet && now - latestAt < FLASH_MS;
		const rows = Math.min(Math.max(items.length, 1), MAX_ROWS);

		return {
			active: flashing,
			priority: 72,
			hidden: items.length === 0,
			accent: DOWNLOADS_CYAN,
			icon: <DownloadIcon size={14} color={DOWNLOADS_CYAN} />,
			compact: latest && {
				left: (
					<div className="flex min-w-0 flex-1 items-center gap-2">
						{latest.browserLogo ? (
							<img src={latest.browserLogo} alt="" className="size-4 flex-none object-contain" draggable={false} />
						) : (
							<DownloadIcon size={14} color={DOWNLOADS_CYAN} className="shrink-0" />
						)}
						<span className="min-w-0 flex-1 truncate text-[13px] font-medium">{latest.name}</span>
					</div>
				),
				right: <span className="text-[12px] font-medium text-[#38BDF8]">{tDownloadLabel(latest.browser)}</span>,
				width: 340,
			},
			expanded: <DownloadsPanel state={state} />,
			expandedSize: { width: 560, height: 56 + rows * ROW },
			activityKey: flashing && latest ? `dl:${latest.id}:${latest.downloadedAt}` : undefined,
		};
	},
};

function tDownloadLabel(browser: string | null): string {
	return browser ?? "Downloaded";
}
