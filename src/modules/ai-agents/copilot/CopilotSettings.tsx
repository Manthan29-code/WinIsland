import { Block, Row } from "../../../components/ui/card";
import { Chip, Chips } from "../../../components/ui/text";
import { useProvider } from "../../../core/bridge";
import { useT } from "../../../core/i18n";
import { type CopilotState, PROVIDER } from "./useCopilot";

/** VS Code Copilot Chat integration status (local %APPDATA%\Code + GitHub quota). */
export function CopilotSettings() {
	const state = useProvider<Pick<CopilotState, "available" | "hasAuth" | "storageFound" | "vscodeFound">>(PROVIDER);
	const t = useT();

	return (
		<Block>
			<Row label={t("copilot.integration.title")} desc={t("copilot.integration.desc")} />
			<Chips>
				<Chip ok={!!state?.storageFound}>
					{state?.storageFound ? t("copilot.integration.found") : t("copilot.integration.missing")}
				</Chip>
				<Chip ok={!!state?.hasAuth}>
					{state?.hasAuth ? t("copilot.integration.authOk") : t("copilot.integration.authMissing")}
				</Chip>
			</Chips>
		</Block>
	);
}
