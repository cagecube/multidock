import type { Agent } from "./api";

const COLOR_NAMES = ["Blue", "Green", "Amber", "Pink", "Violet", "Teal"];

interface ColorProps {
  colors: string[];
  value: string;
  onChange: (color: string) => void;
}

export function ColorField({ colors, value, onChange }: ColorProps) {
  return (
    <fieldset className="colors">
      <legend>Color</legend>
      {colors.map((color, index) => (
        <label key={color} style={{ "--account": color } as React.CSSProperties}>
          <input
            type="radio"
            name="color"
            checked={value === color}
            onChange={() => onChange(color)}
          />
          <span>{COLOR_NAMES[index] ?? color}</span>
        </label>
      ))}
    </fieldset>
  );
}

interface AgentProps {
  agents: Agent[];
  value: string[];
  onChange: (agents: string[]) => void;
}

export function AgentField({ agents, value, onChange }: AgentProps) {
  return (
    <fieldset>
      <legend>Agents</legend>
      {agents.map((agent) => (
        <label key={agent.id} className="choice">
          <input
            type="checkbox"
            checked={value.includes(agent.id)}
            onChange={(event) =>
              onChange(
                event.target.checked
                  ? [...value, agent.id]
                  : value.filter((id) => id !== agent.id),
              )
            }
          />
          <span>
            {agent.name}
            {agent.problem && <small>{agent.problem}</small>}
            {!agent.problem && !agent.separatesAccounts && (
              <small>All accounts share this agent's login and settings.</small>
            )}
            {!agent.problem && agent.note && <small>{agent.note}</small>}
          </span>
        </label>
      ))}
    </fieldset>
  );
}
