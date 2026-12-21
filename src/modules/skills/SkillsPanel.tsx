import { FolderIcon, FolderOpenIcon, FoldersIcon, SearchIcon } from "lucide-react";
import { type PointerEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { TextButton } from "../../components/ui/button";
import { command } from "../../core/bridge";
import { cn } from "../../core/cn";
import { useT } from "../../core/i18n";
import { draggingFiles, useIsland } from "../../core/island";
import { type SkillItem, type SkillsState, skillsAction } from "./actions";
import { skillsSearchOpen } from "./store";

const DRAG_THRESHOLD = 5;
const COPIED_MS = 1500;
const SKILLS_VIOLET = "#BF5AF2";

/**
 * The Library, listed like the clipboard: one row per dropped folder.
 * Click a row to copy the folder to the clipboard, double-click (or the folder
 * button) to open it in Explorer, or drag it out to another app. The search
 * button filters rows by folder name or path.
 */
export function SkillsPanel({ state }: { state: SkillsState | undefined }) {
	const t = useT();
	const island = useIsland();
	const dragging = draggingFiles.use();
	const open = skillsSearchOpen.use();
	const [query, setQuery] = useState("");
	const input = useRef<HTMLInputElement>(null);
	const items = state?.items ?? [];
	const q = query.trim().toLowerCase();
	const shown = q ? items.filter((i) => i.name.toLowerCase().includes(q) || i.path.toLowerCase().includes(q)) : items;

	// biome-ignore lint/correctness/useExhaustiveDependencies: unmount only
	useEffect(
		() => () => {
			skillsSearchOpen.set(false);
			island.keepOpen(false, "skills");
		},
		[],
	);

	const takeKeyboard = () => {
		island.keepOpen(true, "skills");
		command("focus_island");
		window.setTimeout(() => input.current?.focus(), 30);
	};

	const closeSearch = () => {
		skillsSearchOpen.set(false);
		setQuery("");
		island.keepOpen(false, "skills");
	};

	const toggleSearch = () => {
		if (open) {
			closeSearch();
			return;
		}
		skillsSearchOpen.set(true);
		// Focus once the field has rendered.
		island.keepOpen(true, "skills");
		command("focus_island");
		window.setTimeout(() => input.current?.focus(), 30);
	};

	return (
		<div className="flex h-full flex-col gap-1.5" onClick={(e) => e.stopPropagation()}>
			<div className="flex items-center justify-between gap-2">
				<div className="flex min-w-0 items-center gap-1.5">
					<span className={cn("truncate text-[12px]", dragging ? "text-[#BF5AF2]" : "text-text-dim")}>
						{dragging ? t("skills.drop") : items.length ? t("skills.hint") : t("skills.empty")}
					</span>
					{items.length > 0 && (
						<button
							type="button"
							title={t("skills.search")}
							aria-label={t("skills.search")}
							aria-expanded={open}
							data-no-drag
							onClick={toggleSearch}
							className={cn(
								"grid size-5.5 flex-none cursor-pointer place-items-center rounded-[7px] transition-colors",
								open ? "bg-[#BF5AF2]/18 text-[#BF5AF2]" : "text-text-dim hover:bg-white/8 hover:text-text",
							)}
						>
							<SearchIcon size={13} />
						</button>
					)}
				</div>
				{items.length > 0 && (
					<TextButton className="flex-none" onClick={() => skillsAction("clear")}>
						{t("skills.clear")}
					</TextButton>
				)}
			</div>
			{open && (
				<div className="flex h-8 flex-none items-center gap-1.5 rounded-[10px] bg-white/7 pr-1.5 pl-2.5" data-no-drag>
					<SearchIcon size={13} color={SKILLS_VIOLET} />
					<input
						ref={input}
						className="h-full min-w-0 flex-1 bg-transparent px-1 text-[12.5px] text-text outline-none select-text placeholder:text-text-faint"
						value={query}
						placeholder={t("skills.search")}
						spellCheck={false}
						onChange={(e) => setQuery(e.target.value)}
						onMouseDown={takeKeyboard}
						onKeyDown={(e) => {
							if (e.key === "Escape") {
								e.preventDefault();
								if (query) setQuery("");
								else closeSearch();
							}
						}}
						onFocus={() => island.keepOpen(true, "skills")}
						onBlur={() => island.keepOpen(false, "skills")}
					/>
					{query && (
						<button
							type="button"
							className="grid size-5 flex-none cursor-pointer place-items-center rounded-full text-[14px] leading-none text-text-dim hover:bg-white/10 hover:text-text"
							title={t("skills.clearSearch")}
							onMouseDown={(e) => e.preventDefault()}
							onClick={() => {
								setQuery("");
								input.current?.focus();
							}}
						>
							×
						</button>
					)}
				</div>
			)}
			<ul
				className={cn(
					"min-h-0 flex-1 list-none overflow-y-auto rounded-[14px] p-0.5 transition-[background,box-shadow] duration-200 [scrollbar-width:none]",
					dragging && "bg-[rgba(191,90,242,0.07)] shadow-[inset_0_0_0_1.5px_rgba(191,90,242,0.5)]",
				)}
				data-scroll
			>
				{shown.map((item) => (
					<Row key={item.path} item={item} />
				))}
				{!items.length && (
					<li className="grid h-full place-items-center text-text-faint">
						<FoldersIcon size={22} />
					</li>
				)}
				{items.length > 0 && !shown.length && (
					<li className="grid h-full place-items-center text-[12px] text-text-faint">{t("skills.noMatch")}</li>
				)}
			</ul>
		</div>
	);
}

function Row({ item }: { item: SkillItem }) {
	const t = useT();
	const [copied, setCopied] = useState(false);
	const press = useRef<{ x: number; y: number; id: number } | null>(null);
	const dragged = useRef(false);

	const copy = async () => {
		if (!item.exists) return;
		try {
			await skillsAction("copy", item.path);
		} catch {
			return;
		}
		setCopied(true);
		window.setTimeout(() => setCopied(false), COPIED_MS);
	};

	// Drag it out to any app (Explorer, a chat, an e-mail…): the OS takes over
	// the drag once the pointer has moved a little with the button down.
	const onPointerDown = (e: PointerEvent) => {
		if (e.button !== 0 || (e.target as Element).closest("button")) return;
		e.stopPropagation();
		dragged.current = false;
		press.current = { x: e.clientX, y: e.clientY, id: e.pointerId };
	};
	const onPointerMove = (e: PointerEvent) => {
		const p = press.current;
		if (!p || p.id !== e.pointerId || (e.buttons & 1) === 0) return;
		if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < DRAG_THRESHOLD) return;
		press.current = null;
		dragged.current = true;
		if (item.exists) skillsAction("drag", item.path);
	};

	return (
		<li
			className={cn(
				"group relative flex h-12 cursor-pointer items-center gap-2.5 rounded-xl px-2 hover:bg-white/6",
				!item.exists && "cursor-default opacity-45 hover:bg-transparent",
			)}
			title={item.exists ? item.path : `${t("skills.missing")}\n${item.path}`}
			data-no-drag
			onPointerDown={onPointerDown}
			onPointerMove={onPointerMove}
			onPointerUp={() => {
				press.current = null;
			}}
			onClick={() => {
				if (dragged.current) {
					dragged.current = false;
					return;
				}
				copy();
			}}
			onDoubleClick={() => {
				if (item.exists) skillsAction("open", item.path);
			}}
		>
			<span className="grid size-9 flex-none place-items-center rounded-[9px] bg-white/7">
				<FolderIcon size={15} color={item.exists ? SKILLS_VIOLET : "#8E8E93"} />
			</span>
			<div className="flex min-w-0 flex-1 flex-col gap-px">
				<span className="truncate text-[13px] font-semibold">{item.name}</span>
				{copied ? (
					<span className="truncate text-[11.5px] font-semibold text-[#30d158]">{t("skills.copied")}</span>
				) : (
					<span className={cn("truncate text-[11.5px]", item.exists ? "text-text-dim" : "text-danger")}>
						{item.exists ? item.path : t("skills.missing")}
					</span>
				)}
			</div>
			<div className="hidden flex-none gap-1 group-hover:flex">
				{item.exists && (
					<RowAction
						icon={<FolderOpenIcon size={11} />}
						label={t("skills.reveal")}
						onClick={() => skillsAction("reveal", item.path)}
					/>
				)}
				<RowAction icon="×" label={t("skills.remove")} onClick={() => skillsAction("remove", item.path)} />
			</div>
		</li>
	);
}

function RowAction({ icon, label, onClick }: { icon: ReactNode; label: string; onClick: () => void }) {
	return (
		<button
			type="button"
			className="grid size-6 place-items-center rounded-full bg-[#3a3a3c] text-[14px] leading-none hover:bg-[#4a4a4e]"
			title={label}
			onClick={(e) => {
				e.stopPropagation();
				onClick();
			}}
			onDoubleClick={(e) => e.stopPropagation()}
		>
			{icon}
		</button>
	);
}
