import { Collapsible } from "../../../../components/ui/card";
import { setSetting, useSetting } from "../../../../core/settings";
import { Toggle } from "../../../../settings/components/Toggle";
import { agentEnabled } from "../../settings";
import type { AgentDefinition } from "../types";

/** Each agent's settings folded under its own name, with an enable/disable toggle. */
export function AgentsSettings({ agents }: { agents: AgentDefinition[] }) {
	return (
		<>{agents.map((a) => a.SettingsSection && <AgentCollapsible key={a.id} agent={a} Section={a.SettingsSection} />)}</>
	);
}

function AgentCollapsible({
	agent,
	Section,
}: {
	agent: AgentDefinition;
	Section: NonNullable<AgentDefinition["SettingsSection"]>;
}) {
	const def = agentEnabled(agent.id);
	const enabled = useSetting(def);

	return (
		<Collapsible
			title={agent.name}
			icon={
				<span
					className="flex text-(--agent) transition-opacity"
					style={{ "--agent": agent.color, opacity: enabled ? 1 : 0.4 } as React.CSSProperties}
				>
					<agent.Icon size={16} />
				</span>
			}
			right={<Toggle checked={enabled} onChange={(v) => setSetting(def, v)} />}
		>
			<div className={enabled ? undefined : "pointer-events-none opacity-45"}>
				<Section />
			</div>
		</Collapsible>
	);
}
