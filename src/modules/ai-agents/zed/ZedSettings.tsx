import { Block, Row } from "../../../components/ui/card";
import { Chip, Chips } from "../../../components/ui/text";
import { useProvider } from "../../../core/bridge";
import { useT } from "../../../core/i18n";
import { PROVIDER, type ZedState } from "./useZed";

/** Zed IDE auto-detection status (executable + local metadata DB/threads path). */
export function ZedSettings() {
	const state = useProvider<Pick<ZedState, "zedFound" | "storageFound" | "exePath" | "metadataPath">>(PROVIDER);
	const t = useT();

	return (
		<Block>
			<Row
				label={t("zed.integration.title")}
				desc={state?.metadataPath ?? state?.exePath ?? t("zed.integration.desc")}
			/>
			<Chips>
				<Chip ok={!!state?.zedFound}>
					{state?.zedFound ? t("zed.integration.exeFound") : t("zed.integration.exeMissing")}
				</Chip>
				<Chip ok={!!state?.storageFound}>
					{state?.storageFound ? t("zed.integration.found") : t("zed.integration.missing")}
				</Chip>
			</Chips>
		</Block>
	);
}
