import { useEffect, useState } from "react";
import { Badge } from "../../../components/Glyph";
import { SnapScroll } from "../../../components/SnapScroll";
import { TextButton } from "../../../components/ui/button";
import { Empty, SectionLabel } from "../../../components/ui/text";
import { providerAction } from "../../../core/bridge";
import { useT } from "../../../core/i18n";
import { formatAgo, useNow } from "../../ai-agents/common/format";
import { NOTIFICATION_BLUE, NOTIFICATIONS_PROVIDER, type NotificationsState } from "../types";

const CARD_H = 60;

/** Latest notifications (1 visible at a time with gallery-style vertical snap scrolling). */
export function NotificationsPanel({ state }: { state: NotificationsState | undefined }) {
	const t = useT();
	const now = useNow(30_000);
	const items = state?.items ?? [];
	const unread = items.some((i) => !i.read);
	const [index, setIndex] = useState(0);

	// Looking at the list counts as reading it.
	useEffect(() => {
		if (unread) providerAction(NOTIFICATIONS_PROVIDER, "markRead");
	}, [unread]);

	const activeIndex = Math.min(index, Math.max(0, items.length - 1));

	return (
		<div className="flex h-full flex-col">
			<div className="mb-1 flex h-5 items-center justify-between">
				<div className="flex items-center gap-2">
					<SectionLabel>{t("notifications.title")}</SectionLabel>
					{items.length > 1 && (
						<span className="text-[11px] font-semibold tabular-nums text-text-faint">
							{activeIndex + 1} / {items.length}
						</span>
					)}
				</div>
				{items.length > 0 && (
					<TextButton
						onClick={(e) => {
							e.stopPropagation();
							providerAction(NOTIFICATIONS_PROVIDER, "clear");
						}}
					>
						{t("notifications.clear")}
					</TextButton>
				)}
			</div>
			{items.length === 0 ? (
				<Empty>
					{state?.access && state.access !== "allowed"
						? t(`notifications.access.${state.access}`)
						: t("notifications.empty")}
				</Empty>
			) : (
				<SnapScroll
					stepHeight={CARD_H}
					totalSteps={items.length}
					visibleSteps={1}
					viewportHeight={CARD_H}
					index={activeIndex}
					onIndexChange={setIndex}
				>
					<ul className="m-0 list-none p-0">
						{items.map((item) => (
							<li
								key={item.id}
								style={{ height: CARD_H }}
								className="flex cursor-pointer items-center gap-3 rounded-xl px-2.5 transition-colors duration-150 hover:bg-white/5"
								title={item.app ? t("notifications.open", { app: item.app }) : undefined}
								onClick={(e) => {
									e.stopPropagation();
									providerAction(NOTIFICATIONS_PROVIDER, "open", item.id);
								}}
							>
								<Badge icon="bell" image={item.logo} color={NOTIFICATION_BLUE} size={34} radius={10} glyphSize={14} />
								<div className="flex min-w-0 flex-1 flex-col justify-center">
									{item.app && (
										<span className="truncate text-[11px] leading-tight font-semibold text-text-faint">{item.app}</span>
									)}
									<span className="truncate text-[13px] leading-snug font-semibold">{item.title}</span>
									{item.body && <span className="truncate text-[12px] leading-tight text-text-dim">{item.body}</span>}
								</div>
								<span className="flex-none self-start pt-2 text-[11px] text-text-faint">
									{formatAgo(t, item.receivedAt, now)}
								</span>
							</li>
						))}
					</ul>
				</SnapScroll>
			)}
		</div>
	);
}
