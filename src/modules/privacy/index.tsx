import { ShieldCheckIcon } from "lucide-react";
import { Block, Desc } from "../../components/ui/card";
import { useT } from "../../core/i18n";
import type { IslandModule } from "../../core/types";

export interface PrivacyState {
	enabled: boolean;
	mic: boolean;
	camera: boolean;
}

export const PRIVACY_PROVIDER = "privacy";

function PrivacySettings() {
	const t = useT();
	return (
		<Block>
			<Desc>{t("privacy.desc")}</Desc>
		</Block>
	);
}

/**
 * Mic & Camera privacy indicators shown on the left (yellow) and right (red)
 * sides of the collapsed pill's clock. Has no expanded tab of its own.
 */
export const privacyModule: IslandModule = {
	id: "privacy",
	title: "privacy.title",
	settingsIcon: <ShieldCheckIcon size={14} />,
	SettingsSection: PrivacySettings,
	useView: () => ({
		active: false,
		priority: 0,
		hidden: true,
		accent: "#FFD60A",
		icon: <ShieldCheckIcon size={14} />,
		expanded: null,
		expandedSize: { width: 320, height: 120 },
	}),
};
