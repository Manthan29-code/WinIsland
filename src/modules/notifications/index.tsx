import { BellIcon } from "lucide-react";
import { useEffect, useState } from "react";
/**
 * Windows notifications — WhatsApp, Teams, Outlook… mirrored into the
 * island. New ones arrive as alerts (through the activities module); this
 * module keeps the recent history. Backend: `src-tauri/src/providers/notifications/`.
 */
import { Badge } from "../../components/Glyph";
import { Marquee } from "../../components/Marquee";
import { useProvider } from "../../core/bridge";
import { useSetting } from "../../core/settings";
import type { IslandModule, ModuleView } from "../../core/types";
import { NotificationsPanel } from "./components/NotificationsPanel";
import { NotificationsSettings } from "./components/NotificationsSettings";
import { notificationPillDuration, pillSeconds } from "./settings";
import { NOTIFICATION_BLUE, NOTIFICATIONS_PROVIDER, type NotificationsState } from "./types";

const SINGLE_CARD_H = 60;
const EMPTY_H = 44;

export const notificationsModule: IslandModule = {
	id: "notifications",
	title: "notifications.title",
	settingsIcon: <BellIcon size={14} />,
	SettingsSection: NotificationsSettings,
	useView(): ModuleView {
		const state = useProvider<NotificationsState>(NOTIFICATIONS_PROVIDER);
		const items = state?.items ?? [];
		const pillMs = pillSeconds(useSetting(notificationPillDuration)) * 1000;
		const unread = items.filter((i) => !i.read);
		const latest = items[0];
		const latestId = latest?.id;
		const latestAt = latest?.receivedAt ?? 0;
		const latestRead = latest?.read ?? false;
		const [now, setNow] = useState(() => Date.now());

		// Wake up exactly when the latest notification's pill time runs out.
		useEffect(() => {
			if (latestId === undefined || latestRead) return;
			setNow(Date.now());
			const remaining = latestAt + pillMs - Date.now();
			if (remaining <= 0) return;
			const timer = window.setTimeout(() => setNow(Date.now()), remaining + 30);
			return () => window.clearTimeout(timer);
		}, [latestId, latestAt, latestRead, pillMs]);

		const recent = latestId !== undefined && !latestRead && now - latestAt < pillMs;

		return {
			active: recent,
			priority: 30,
			hidden: items.length === 0,
			accent: NOTIFICATION_BLUE,
			icon: <BellIcon size={14} color={NOTIFICATION_BLUE} />,
			compact: latest && {
				left: (
					<>
						<Badge icon="bell" image={latest.logo} color={NOTIFICATION_BLUE} size={24} radius={7} glyphSize={12} />
						<Marquee text={latest.title} className="min-w-0 flex-1 text-[13px] font-semibold" />
					</>
				),
				right:
					unread.length > 1 ? (
						<span className="text-[12px] font-[650] text-[#0a84ff]">+{unread.length - 1}</span>
					) : null,
				width: 340,
			},
			expanded: <NotificationsPanel state={state} />,
			expandedSize: { width: 560, height: 32 + 24 + (items.length > 0 ? SINGLE_CARD_H : EMPTY_H) },
		};
	},
};
