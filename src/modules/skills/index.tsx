import { FolderOpenIcon, FoldersIcon, XIcon } from "lucide-react";
/**
 * Library — a persistent library of folders. Drop folders on the Library box
 * of the drop picker; click a row to copy the whole folder to the Windows
 * clipboard, double-click to open it, or drag it out to another app. Only the
 * folder paths are stored (`skills.json`); the files stay where they are.
 * Backend: `src-tauri/src/providers/skills.rs`.
 */
import { Button, IconButton } from "../../components/ui/button";
import { Block, Desc, Divider, List, ListItem, RowText } from "../../components/ui/card";
import { useProvider } from "../../core/bridge";
import { cn } from "../../core/cn";
import { useT } from "../../core/i18n";
import type { IslandModule, ModuleView } from "../../core/types";
import { SKILLS_PROVIDER, type SkillsState, skillsAction } from "./actions";
import { SkillsPanel } from "./SkillsPanel";
import { skillsSearchOpen } from "./store";

const SKILLS_VIOLET = "#BF5AF2";
const ROW = 48;
/** The panel keeps room for three rows; more folders scroll. */
const MAX_ROWS = 3;
/** The search field (h-8) plus the gap above the list. */
const SEARCH_ROW = 38;

function SkillsSettings() {
	const t = useT();
	const state = useProvider<SkillsState>(SKILLS_PROVIDER);
	const items = state?.items ?? [];

	return (
		<>
			<Block>
				<div className="flex items-start justify-between gap-3">
					<RowText label={t("skills.title")} desc={t("skills.hint")} />
					{items.length > 0 && (
						<Button variant="danger" onClick={() => skillsAction("clear")}>
							{t("skills.clear")}
						</Button>
					)}
				</div>
				{items.length ? (
					<List>
						{items.map((item) => (
							<ListItem
								key={item.path}
								name={
									<span className="flex min-w-0 flex-col" title={item.path}>
										<span className="truncate">{item.name}</span>
										<span
											className={cn(
												"truncate text-[11px] font-normal",
												item.exists ? "text-text-faint" : "text-danger",
											)}
										>
											{item.exists ? item.path : `${t("skills.missing")} · ${item.path}`}
										</span>
									</span>
								}
							>
								{item.exists && (
									<IconButton
										size="sm"
										tone="dim"
										title={t("skills.reveal")}
										onClick={() => skillsAction("reveal", item.path)}
									>
										<FolderOpenIcon size={13} />
									</IconButton>
								)}
								<IconButton
									size="sm"
									tone="danger"
									title={t("skills.remove")}
									onClick={() => skillsAction("remove", item.path)}
								>
									<XIcon size={12} />
								</IconButton>
							</ListItem>
						))}
					</List>
				) : (
					<Desc>{t("skills.empty")}</Desc>
				)}
			</Block>
			<Divider />
			<Block className="pt-3">
				<Desc>{t("skills.privacy")}</Desc>
			</Block>
		</>
	);
}

export const skillsModule: IslandModule = {
	id: "skills",
	title: "skills.title",
	settingsIcon: <FoldersIcon size={14} />,
	SettingsSection: SkillsSettings,
	useView(): ModuleView {
		const state = useProvider<SkillsState>(SKILLS_PROVIDER);
		const searching = skillsSearchOpen.use();

		return {
			active: false,
			priority: 0,
			accent: SKILLS_VIOLET,
			icon: <FoldersIcon size={14} color={SKILLS_VIOLET} />,
			expanded: <SkillsPanel state={state} />,
			expandedSize: { width: 560, height: 56 + (searching ? SEARCH_ROW : 0) + MAX_ROWS * ROW },
		};
	},
};
