import { Block, Desc, Divider, Row } from "../../../components/ui/card";
import { Segmented } from "../../../components/ui/form";
import { useT } from "../../../core/i18n";
import { setSetting, useSetting } from "../../../core/settings";
import { type EyeCareSide, type EyeCareSize, eyecareSideSetting, eyecareSizeSetting } from "../settings";

export function EyeCareSettings() {
	const t = useT();
	const side = useSetting(eyecareSideSetting);
	const size = useSetting(eyecareSizeSetting);

	const sideOptions: { value: EyeCareSide; label: string }[] = [
		{ value: "left", label: t("eyecare.side.left") },
		{ value: "right", label: t("eyecare.side.right") },
	];

	const sizeOptions: { value: EyeCareSize; label: string }[] = [
		{ value: "sm", label: t("eyecare.size.sm") },
		{ value: "md", label: t("eyecare.size.md") },
		{ value: "lg", label: t("eyecare.size.lg") },
	];

	return (
		<>
			<Row label={t("eyecare.side.label")} desc={t("eyecare.side.desc")}>
				<Segmented options={sideOptions} value={side} onChange={(v) => setSetting(eyecareSideSetting, v)} />
			</Row>
			<Divider />
			<Row label={t("eyecare.size.label")} desc={t("eyecare.size.desc")}>
				<Segmented options={sizeOptions} value={size} onChange={(v) => setSetting(eyecareSizeSetting, v)} />
			</Row>
			<Divider />
			<Block className="pt-3">
				<Desc>{t("eyecare.ruleDesc")}</Desc>
			</Block>
		</>
	);
}
