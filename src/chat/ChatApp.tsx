import { useEffect, useMemo, useRef, useState } from "react";
import {
  Bubble,
  Conversations,
  Prompts,
  Sender,
  Think,
  ThoughtChain,
  Welcome,
  XProvider,
} from "@ant-design/x";
import { Button, Input, Select, theme as antdTheme } from "antd";
import {
  CloseOutlined,
  ExportOutlined,
  PlusOutlined,
} from "@ant-design/icons";
import { Markdown } from "./Markdown";
import { api, streamJob, type ApiOptions } from "./api";
import type {
  AgentAlert,
  AgentSkill,
  ChatMessage,
  ChatProps,
  ChatSession,
} from "./types";
import { uid } from "./types";

function formatAlertBlock(alerts: AgentAlert[]): string {
  if (alerts.length === 0) return "";
  const NL = String.fromCharCode(10);
  const lines = alerts.map((alert) => {
    const when = alert.ts ? new Date(alert.ts * 1000).toLocaleString() : "--";
    const instance = alert.instance ? `，实例 ${alert.instance}` : "";
    return (
      `- [${alert.severity}] ${alert.title}（${alert.source.toUpperCase()}，${alert.status}，${when}${instance}）` +
      NL +
      `  ID: ${alert.id}`
    );
  });
  return `【关联告警】` + NL + lines.join(NL);
}

function friendlyError(error: unknown): string {
  const text = String(error);
  if (/Failed to fetch|NetworkError|Load failed|ERR_CONNECTION/i.test(text)) {
    return "无法连接 Agent 服务。请先在电脑上启动 agent-service（运行 start.bat），并确认设置里的服务地址正确。";
  }
  return text;
}

function AssistantContent({ message }: { message: ChatMessage }) {
  const tools = (message.tools ?? []).map((tool) => ({
    key: tool.id,
    title: tool.name,
    description:
      typeof tool.args === "string" ? tool.args : JSON.stringify(tool.args ?? {}),
    status:
      tool.status === "success"
        ? ("success" as const)
        : tool.status === "error"
          ? ("error" as const)
          : ("loading" as const),
  }));
  return (
    <div className="assistant">
      {message.thinking ? (
        <Think
          title="思考过程"
          loading={Boolean(message.streaming && !message.content)}
          defaultExpanded={false}
        >
          <div className="think-text">{message.thinking}</div>
        </Think>
      ) : null}
      {tools.length > 0 ? <ThoughtChain items={tools as any} /> : null}
      {message.error ? (
        <div className="msg-error">{message.error}</div>
      ) : message.content ? (
        <Markdown text={message.content} />
      ) : null}
    </div>
  );
}

export default function ChatApp(props: ChatProps) {
  const isStandalone = props.mode === "standalone";
  const opts: ApiOptions = useMemo(
    () => ({
      base: (props.agentUrl || "").replace(/\/+$/, ""),
      token: props.agentToken || "",
    }),
    [props.agentUrl, props.agentToken],
  );

  const [sessions, setSessions] = useState<ChatSession[]>([]);
  const [activeSession, setActiveSession] = useState<string | null>(null);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState("");
  const [loading, setLoading] = useState(false);
  const [skills, setSkills] = useState<AgentSkill[]>([]);
  const [attachedAlerts, setAttachedAlerts] = useState<AgentAlert[]>([]);
  const [selectedSkills, setSelectedSkills] = useState<AgentSkill[]>([]);
  const [picker, setPicker] = useState<"alert" | "skill" | null>(null);
  const [alertOptions, setAlertOptions] = useState<AgentAlert[]>([]);
  const [alertQuery, setAlertQuery] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [contextTokens, setContextTokens] = useState(0);
  const [contextLimit, setContextLimit] = useState(32000);
  const [compacting, setCompacting] = useState(false);
  const [favorites, setFavorites] = useState<string[]>(() => {
    try {
      return JSON.parse(localStorage.getItem("mi.favoriteSkills") || "[]");
    } catch {
      return [];
    }
  });
  const booted = useRef(false);
  const sendRef = useRef<(text: string, sessionId?: string | null, alerts?: AgentAlert[]) => Promise<void>>();

  useEffect(() => {
    if (booted.current) return;
    booted.current = true;
    void bootstrap();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function bootstrap() {
    try {
      const [skillList, sessionList] = await Promise.all([
        api.skills(opts),
        api.sessions(opts),
      ]);
      setSkills(skillList);
      let sessionId: string;
      if (sessionList.length > 0) {
        sessionId = sessionList[0].id;
        setSessions(sessionList);
        await selectSession(sessionId, sessionList);
      } else {
        const created = await api.createSession(opts);
        sessionId = created.id;
        setSessions([created]);
        setActiveSession(created.id);
      }
      if (props.initialAlert) {
        setAttachedAlerts([props.initialAlert]);
        const initialSkill = props.initialSkill
          ? skillList.find((skill) => skill.id === props.initialSkill) ?? null
          : null;
        if (initialSkill) setSelectedSkills([initialSkill]);
        const prompt =
          props.initialPrompt ||
          "请深度分析这条告警，给出结论、影响面、时间线、根因、证据链和建议。";
        window.setTimeout(() => {
          void sendRef.current?.(
            prompt,
            sessionId,
            [props.initialAlert!],
            initialSkill ? [initialSkill] : [],
          );
        }, 300);
      }
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function refreshSessions(): Promise<ChatSession[]> {
    const list = await api.sessions(opts);
    setSessions(list);
    return list;
  }

  async function selectSession(id: string, list?: ChatSession[]) {
    try {
      const data = await api.session(opts, id);
      setActiveSession(id);
      setContextTokens(data.tokens ?? 0);
      setContextLimit(data.context_limit ?? 32000);
      setMessages(
        (data.messages || []).map((message) => ({
          key: uid(),
          role: message.role === "user" ? "user" : "assistant",
          content: message.content,
        })),
      );
      if (list) setSessions(list);
      else await refreshSessions();
      setError("");
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function newSession() {
    try {
      const created = await api.createSession(opts);
      setSessions((prev) => [created, ...prev]);
      setActiveSession(created.id);
      setMessages([]);
      setInput("");
      setAttachedAlerts([]);
      setSelectedSkills([]);
      setError("");
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function deleteSession(id: string) {
    try {
      await api.deleteSession(opts, id);
      const list = await refreshSessions();
      if (activeSession === id) {
        if (list.length > 0) await selectSession(list[0].id, list);
        else await newSession();
      }
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function renameSession(id: string, title: string) {
    try {
      await api.renameSession(opts, id, title);
      await refreshSessions();
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  function updateAssistant(key: string, patch: (message: ChatMessage) => ChatMessage) {
    setMessages((prev) =>
      prev.map((message) => (message.key === key ? patch(message) : message)),
    );
  }

  async function send(
    text: string,
    sessionId: string | null = activeSession,
    alerts: AgentAlert[] = attachedAlerts,
    skillsOverride?: AgentSkill[],
  ) {
    const message = text.trim();
    if (!message || loading) return;
    let sid = sessionId;
    try {
      if (!sid) {
        const created = await api.createSession(opts);
        sid = created.id;
        setSessions((prev) => [created, ...prev]);
        setActiveSession(sid);
      }
      const userKey = uid();
      const aiKey = uid();
      const alertBlock = formatAlertBlock(alerts);
      const storedMessage = alertBlock ? `${alertBlock}

${message}` : message;
      setMessages((prev) => [
        ...prev,
        { key: userKey, role: "user", content: storedMessage },
        { key: aiKey, role: "assistant", content: "", thinking: "", tools: [], streaming: true },
      ]);
      setInput("");
      setLoading(true);
      setError("");

      const res = await api.chat(opts, {
        session_id: sid,
        message: storedMessage,
        alert_ids: alerts.map((alert) => alert.id),
        skills: (skillsOverride ?? selectedSkills).map((skill) => skill.id),
      });
      setActiveSession(res.session_id);

      await streamJob(opts, res.job_id, (event) => {
        if (event.type === "text") {
          updateAssistant(aiKey, (m) => ({ ...m, content: m.content + (event.delta ?? "") }));
        } else if (event.type === "thinking") {
          updateAssistant(aiKey, (m) => ({ ...m, thinking: (m.thinking ?? "") + (event.delta ?? "") }));
        } else if (event.type === "tool_call") {
          updateAssistant(aiKey, (m) => ({
            ...m,
            tools: [
              ...(m.tools ?? []),
              { id: uid(), name: event.name, args: event.args, status: "pending" },
            ],
          }));
        } else if (event.type === "tool_result") {
          updateAssistant(aiKey, (m) => ({
            ...m,
            tools: (m.tools ?? []).map((tool) =>
              tool.status === "pending" ? { ...tool, status: "success" } : tool,
            ),
          }));
        } else if (event.type === "context") {
          setContextTokens(event.tokens ?? 0);
          setContextLimit(event.limit ?? contextLimit);
        } else if (event.type === "compaction") {
          if (event.status === "start") {
            setCompacting(true);
          } else if (event.status === "done") {
            setCompacting(false);
            setContextTokens(event.after_tokens ?? contextTokens);
            updateAssistant(aiKey, (m) => ({
              ...m,
              tools: [
                ...(m.tools ?? []),
                {
                  id: uid(),
                  name: `上下文压缩 ${event.before_tokens}→${event.after_tokens} tokens`,
                  status: "success",
                },
              ],
            }));
          } else {
            setCompacting(false);
            setError(event.message ?? "上下文压缩失败");
          }
        } else if (event.type === "report") {
          updateAssistant(aiKey, (m) => ({ ...m, content: event.markdown ?? m.content, streaming: false }));
        } else if (event.type === "error") {
          updateAssistant(aiKey, (m) => ({ ...m, error: event.message ?? "分析失败", streaming: false }));
        } else if (event.type === "end") {
          updateAssistant(aiKey, (m) => ({ ...m, streaming: false }));
        }
      });
      await refreshSessions();
    } catch (e) {
      setError(friendlyError(e));
    } finally {
      setLoading(false);
      setAttachedAlerts([]);
      setSelectedSkills([]);
    }
  }
  useEffect(() => {
    sendRef.current = send;
  });

  function onInputChange(value: string) {
    setInput(value);
    if (/@[^@\s]*$/.test(value)) {
      setPicker("alert");
      setAlertQuery(value.match(/@([^@\s]*)$/)?.[1] ?? "");
      return;
    }
    if (/\/[^\s/]*$/.test(value)) {
      setPicker("skill");
      return;
    }
    if (picker) setPicker(null);
  }

  async function loadAlerts(query: string) {
    try {
      setAlertOptions(await api.searchAlerts(opts, query));
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  function openPicker(kind: "alert" | "skill") {
    setPicker(kind);
    if (kind === "alert") {
      setAlertQuery("");
      void loadAlerts("");
    }
  }

  function pickAlert(alert: AgentAlert) {
    setAttachedAlerts((prev) =>
      prev.some((item) => item.id === alert.id) ? prev : [...prev, alert],
    );
    setInput((prev) => prev.replace(/@[^@\s]*$/, "").trimEnd());
    setPicker(null);
  }

  function pickSkill(skill: AgentSkill) {
    setSelectedSkills((prev) =>
      prev.some((item) => item.id === skill.id) ? prev : [...prev, skill],
    );
    setInput((prev) => prev.replace(/\/[^\s/]*$/, "").trimEnd());
    setPicker(null);
  }

  async function compactNow() {
    if (!activeSession || compacting) return;
    setCompacting(true);
    setNotice("");
    try {
      const result = await api.compactSession(opts, activeSession);
      setContextTokens(result.after_tokens);
      setNotice(
        `上下文已压缩：${result.before_tokens} → ${result.after_tokens} tokens（${result.compacted} 条旧消息）`,
      );
      await selectSession(activeSession);
    } catch (e) {
      setError(friendlyError(e));
    } finally {
      setCompacting(false);
    }
  }

  function toggleFavorite(id: string) {
    setFavorites((prev) => {
      const next = prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id];
      localStorage.setItem("mi.favoriteSkills", JSON.stringify(next));
      return next;
    });
  }

  const bubbleItems = messages.map((message) => ({
    key: message.key,
    role: message.role === "user" ? "user" : "ai",
    content:
      message.role === "assistant" ? (
        <AssistantContent message={message} />
      ) : (
        <div className="user-text">{message.content}</div>
      ),
    loading: message.role === "assistant" && !message.content && !message.error,
  }));

  const chips = (
    <div className="chips">
      {attachedAlerts.map((alert) => (
        <span key={alert.id} className="chip">
          @ {alert.title.slice(0, 22)}
          <button onClick={() => setAttachedAlerts((prev) => prev.filter((a) => a.id !== alert.id))}>
            ✕
          </button>
        </span>
      ))}
      {selectedSkills.map((skill) => (
        <span key={skill.id} className="chip skill">
          / {skill.name}
          <button onClick={() => setSelectedSkills((prev) => prev.filter((s) => s.id !== skill.id))}>
            ✕
          </button>
        </span>
      ))}
    </div>
  );

  return (
    <XProvider
      theme={{
        algorithm: antdTheme.darkAlgorithm,
        token: {
          colorPrimary: "#f5a524",
          colorBgBase: "#1a1a19",
          colorBgContainer: "#232322",
          colorBorder: "#3a3a38",
          borderRadius: 8,
          fontSize: 12,
        },
      }}
    >
      <div className={`chat ${isStandalone ? "standalone" : "panel"}`}>
        {isStandalone && (
          <aside className="sidebar">
            <div className="sidebar-head">
              <span className="brand">mi-monitor 对话</span>
              <Button
                size="small"
                type="primary"
                icon={<PlusOutlined />}
                onClick={() => void newSession()}
              >
                新建
              </Button>
            </div>
            <Conversations
              items={sessions.map((session) => ({ key: session.id, label: session.title }))}
              activeKey={activeSession ?? undefined}
              onActiveChange={(key) => void selectSession(String(key))}
              menu={(item: any) => ({
                items: [
                  { key: "rename", label: "重命名" },
                  { key: "delete", label: "删除", danger: true },
                ],
                onClick: ({ key, domEvent }: any) => {
                  domEvent.stopPropagation();
                  if (key === "delete") void deleteSession(String(item.key));
                  if (key === "rename") {
                    const title = window.prompt("会话名称", String(item.label ?? ""));
                    if (title) void renameSession(String(item.key), title);
                  }
                },
              })}
              groupable={false}
            />
            <div className="sidebar-foot">
              {props.onClose && (
                <Button type="text" size="small" icon={<CloseOutlined />} onClick={props.onClose}>
                  关闭
                </Button>
              )}
            </div>
          </aside>
        )}

        <main className="main">
          <header className="chat-head">
            <div className="chat-title">
              {isStandalone ? (
                <span>对话</span>
              ) : (
                <Select
                  size="small"
                  value={activeSession ?? undefined}
                  onChange={(value) => void selectSession(value)}
                  options={sessions.map((session) => ({
                    value: session.id,
                    label: session.title,
                  }))}
                  popupMatchSelectWidth={false}
                  style={{ minWidth: 150 }}
                />
              )}
            </div>
            <div className="chat-actions">
              <span className="ctx" title="上下文估算（历史 + 系统提示）">
                {Math.round(contextTokens / 100) / 10}k / {Math.round(contextLimit / 1000)}k
              </span>
              <Button
                size="small"
                type="text"
                onClick={() => void compactNow()}
                disabled={compacting || !activeSession}
                title="压缩上下文"
              >
                {compacting ? "压缩中…" : "压缩"}
              </Button>
              {!isStandalone && (
                <Button
                  size="small"
                  type="text"
                  icon={<PlusOutlined />}
                  onClick={() => void newSession()}
                  title="新会话"
                />
              )}
              {!isStandalone && props.onOpenStandalone && (
                <Button
                  size="small"
                  type="text"
                  icon={<ExportOutlined />}
                  onClick={props.onOpenStandalone}
                  title="在新窗口打开"
                />
              )}
              {props.onClose && (
                <Button
                  size="small"
                  type="text"
                  icon={<CloseOutlined />}
                  onClick={props.onClose}
                  title="关闭"
                />
              )}
            </div>
          </header>

          {error && <div className="chat-error">{error}</div>}
          {notice && <div className="chat-notice">{notice}</div>}

          <div className="chat-body">
            {messages.length === 0 ? (
              <div className="empty">
                <Welcome
                  title="告警调查助手"
                  description="用 @ 引用告警，用 / 选择技能，然后提问。"
                />
                <Prompts
                  title="可以这样问"
                  items={[
                    { key: "1", label: "分诊这条告警", description: "判断噪声/需处理/需升级" },
                    { key: "2", label: "追踪根因", description: "时间线 + 指标/链路/日志" },
                    { key: "3", label: "复盘并写入 memory", description: "沉淀结论" },
                  ]}
                  onItemClick={({ data }: any) => setInput(String(data.label))}
                  wrap
                />
              </div>
            ) : (
              <Bubble.List
                items={bubbleItems as any}
                autoScroll
                role={{
                  ai: {
                    placement: "start",
                    variant: "outlined",
                    avatar: <div className="avatar ai">AI</div>,
                  },
                  user: {
                    placement: "end",
                    variant: "filled",
                    avatar: <div className="avatar user">我</div>,
                  },
                }}
              />
            )}
          </div>

          {picker && (
            <div className="picker">
              <div className="picker-head">
                <span>{picker === "alert" ? "选择告警" : "选择技能"}</span>
                <button onClick={() => setPicker(null)}>✕</button>
              </div>
              {picker === "alert" ? (
                <>
                  <Input
                    size="small"
                    value={alertQuery}
                    placeholder="搜索告警，回车搜索"
                    onChange={(event) => setAlertQuery(event.target.value)}
                    onPressEnter={() => void loadAlerts(alertQuery)}
                  />
                  <div className="picker-list">
                    {alertOptions.map((alert) => (
                      <button
                        key={alert.id}
                        className="picker-item"
                        onClick={() => pickAlert(alert)}
                      >
                        <span className={`sev ${alert.severity.toLowerCase()}`}>
                          {alert.severity}
                        </span>
                        <span className="pi-title">{alert.title}</span>
                        <span className="pi-meta">{alert.status}</span>
                      </button>
                    ))}
                    {alertOptions.length === 0 && (
                      <div className="picker-empty">输入关键词后回车搜索</div>
                    )}
                  </div>
                </>
              ) : (
                <div className="picker-list">
                  {skills.map((skill) => (
                    <div key={skill.id} className="picker-item-row">
                      <button className="picker-item" onClick={() => pickSkill(skill)}>
                        <span className="pi-title">/ {skill.name}</span>
                        <span className="pi-meta">{skill.description.slice(0, 48)}</span>
                      </button>
                      <button
                        className="star"
                        title={favorites.includes(skill.id) ? "取消收藏" : "收藏"}
                        onClick={() => toggleFavorite(skill.id)}
                      >
                        {favorites.includes(skill.id) ? "★" : "☆"}
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {favorites.length > 0 && (
            <div className="favs">
              <span className="favs-label">常用</span>
              {skills
                .filter((skill) => favorites.includes(skill.id))
                .map((skill) => (
                  <button
                    key={skill.id}
                    className="chip skill fav"
                    title={skill.description}
                    onClick={() => pickSkill(skill)}
                  >
                    ★ / {skill.name}
                  </button>
                ))}
            </div>
          )}

          {chips}

          <div className="sender-wrap">
            <Sender
              value={input}
              onChange={onInputChange}
              onSubmit={(value) => void send(value)}
              loading={loading}
              placeholder="输入消息：@ 选择告警，/ 选择技能"
              autoSize={{ minRows: 1, maxRows: 4 }}
              prefix={
                <div className="sender-tools">
                  <Button size="small" type="text" onClick={() => openPicker("alert")}>
                    @ 告警
                  </Button>
                  <Button size="small" type="text" onClick={() => openPicker("skill")}>
                    / 技能
                  </Button>
                </div>
              }
            />
          </div>
        </main>
      </div>
    </XProvider>
  );
}
