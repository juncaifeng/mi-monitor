export interface AgentAlert {
  id: string;
  title: string;
  source: string;
  severity: string;
  status: string;
  instance: string | null;
  ts: number;
  detail: string | null;
}

export interface AgentSkill {
  id: string;
  name: string;
  description: string;
}

export interface ChatSession {
  id: string;
  title: string;
  created_at: number;
  updated_at: number;
}

export interface ChatMessage {
  key: string;
  role: "user" | "assistant";
  content: string;
  thinking?: string;
  tools?: ToolStep[];
  streaming?: boolean;
  error?: string;
}

export interface ToolStep {
  id: string;
  name: string;
  args?: unknown;
  status: "pending" | "success" | "error";
}

export interface ChatProps {
  mode: "panel" | "standalone";
  agentUrl: string;
  agentToken: string;
  initialAlert?: AgentAlert | null;
  initialSkill?: string | null;
  initialPrompt?: string | null;
  onClose?: () => void;
  onOpenStandalone?: () => void;
}

export function uid(): string {
  return Math.random().toString(36).slice(2, 10);
}
