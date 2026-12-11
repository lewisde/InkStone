use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use super::Workspace;
use crate::agent::{self, ToolMode};
use crate::llm::{ChatMessage, LlmError};

#[derive(Debug, Clone)]
pub(super) enum AgentItem {
    User(String),
    Assistant(String),
    Tool {
        name: String,
        summary: String,
        detail: String,
        ok: bool,
    },
    Error(String),
    Status(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AgentRunState {
    Idle,
    Running,
}

pub(super) struct AgentPanelState {
    pub input: Entity<InputState>,
    pub items: Vec<AgentItem>,
    pub run_state: AgentRunState,
    pub cancel: Option<Arc<AtomicBool>>,
    pub tool_mode: Option<ToolMode>,
    pub models: Vec<String>,
    pub models_loading: bool,
}

impl AgentPanelState {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(
                "Ask the agent about this project... (Enter to send)",
                window,
                cx,
            );
            state
        });
        Self {
            input,
            items: vec![AgentItem::Status(
                "Agent is ready. Read-only tools: list_files, read_file, search_files.".into(),
            )],
            run_state: AgentRunState::Idle,
            cancel: None,
            tool_mode: None,
            models: Vec::new(),
            models_loading: false,
        }
    }
}

actions!(
    inkstone,
    [ToggleAgentPanel, NewAgentChat, StopAgent, SendAgentPrompt]
);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([crate::kb(
        "secondary-shift-a",
        ToggleAgentPanel,
        Some(super::KEY_CONTEXT),
        cx,
    )]);
}

impl Workspace {
    pub(super) fn toggle_agent_panel(
        &mut self,
        _: &ToggleAgentPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agent_panel_open = !self.agent_panel_open;
        if self.agent_panel_open && self.agent.models.is_empty() && !self.agent.models_loading {
            self.refresh_agent_models(window, cx);
        }
        self.schedule_session_save(cx);
        cx.notify();
    }

    pub(super) fn refresh_agent_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent.models_loading {
            return;
        }
        let client = match self.ai_client.clone() {
            Ok(client) => client,
            Err(err) => {
                self.agent
                    .items
                    .push(AgentItem::Error(format!("AI unavailable: {err}")));
                cx.notify();
                return;
            }
        };
        self.agent.models_loading = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = client.list_models().await;
            _ = this.update_in(cx, |workspace, _window, cx| {
                workspace.agent.models_loading = false;
                match result {
                    Ok(models) => {
                        let count = models.len();
                        workspace.agent.models = models;
                        workspace
                            .agent
                            .items
                            .push(AgentItem::Status(format!("Loaded {count} model(s).")));
                    }
                    Err(err) => {
                        workspace
                            .agent
                            .items
                            .push(AgentItem::Error(format!("Could not list models: {err}")));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn set_agent_chat_model(&mut self, model: Option<String>, cx: &mut Context<Self>) {
        let label = model
            .clone()
            .unwrap_or_else(|| "Server default".to_string());
        self.update_ai_settings(cx, |ai| ai.chat_model = model);
        self.agent
            .items
            .push(AgentItem::Status(format!("Chat model: {label}")));
        cx.notify();
    }

    pub(super) fn new_agent_chat(
        &mut self,
        _: &NewAgentChat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_agent_run();
        self.agent.items.clear();
        self.agent.items.push(AgentItem::Status("New chat.".into()));
        self.agent
            .input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    pub(super) fn stop_agent_action(
        &mut self,
        _: &StopAgent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.agent.run_state == AgentRunState::Running {
            self.stop_agent_run();
            self.agent.items.push(AgentItem::Status("Stopped.".into()));
            cx.notify();
        }
    }

    fn stop_agent_run(&mut self) {
        if let Some(cancel) = self.agent.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.agent.run_state = AgentRunState::Idle;
    }

    pub(super) fn send_agent_prompt_action(
        &mut self,
        _: &SendAgentPrompt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_agent_prompt(window, cx);
    }

    pub(super) fn send_agent_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent.run_state == AgentRunState::Running {
            return;
        }
        let prompt = self.agent.input.read(cx).value().to_string();
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        let client = match self.ai_client.clone() {
            Ok(client) => client,
            Err(err) => {
                self.agent
                    .items
                    .push(AgentItem::Error(format!("AI unavailable: {err}")));
                cx.notify();
                return;
            }
        };
        if !self.settings.ai.enabled {
            self.agent
                .items
                .push(AgentItem::Error("AI is disabled in Settings.".into()));
            cx.notify();
            return;
        }

        let Some(root) = self.agent_root(cx) else {
            self.agent.items.push(AgentItem::Error(
                "Open a folder or file first so the agent has a workspace root.".into(),
            ));
            cx.notify();
            return;
        };

        self.agent
            .input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.agent.items.push(AgentItem::User(prompt.clone()));
        self.agent.items.push(AgentItem::Assistant(String::new()));
        let assistant_index = self.agent.items.len() - 1;
        self.agent.run_state = AgentRunState::Running;
        let cancel = Arc::new(AtomicBool::new(false));
        self.agent.cancel = Some(cancel.clone());
        cx.notify();

        let show_hidden = self.settings.show_hidden_files;
        let tool_mode = self.agent.tool_mode.unwrap_or(ToolMode::Native);
        let history = self.build_agent_messages(&root, tool_mode);

        cx.spawn_in(window, async move |this, cx| {
            let result = run_agent_turn(
                this.clone(),
                cx.clone(),
                AgentTurnRequest {
                    client,
                    root,
                    show_hidden,
                    mode: tool_mode,
                    messages: history,
                    cancel: cancel.clone(),
                    assistant_index,
                },
            )
            .await;
            _ = this.update_in(cx, |workspace, _window, cx| {
                let mine = workspace
                    .agent
                    .cancel
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel));
                if !mine && workspace.agent.run_state == AgentRunState::Running {
                    return;
                }
                workspace.agent.cancel = None;
                workspace.agent.run_state = AgentRunState::Idle;
                match result {
                    Ok(mode_used) => {
                        workspace.agent.tool_mode = Some(mode_used);
                    }
                    Err(AgentRunError::Cancelled) => {}
                    Err(AgentRunError::Failed(msg)) => {
                        workspace.agent.items.push(AgentItem::Error(msg));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn agent_root(&self, cx: &App) -> Option<PathBuf> {
        if let Some(root) = self.sidebar.read(cx).root().map(|p| p.to_path_buf()) {
            return Some(root);
        }
        self.active_buffer()
            .document
            .path()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    }

    fn build_agent_messages(&self, root: &std::path::Path, mode: ToolMode) -> Vec<ChatMessage> {
        let mut messages = vec![ChatMessage::system(agent::system_prompt(root, mode))];
        let mut count = 0usize;
        for item in &self.agent.items {
            match item {
                AgentItem::User(text) => {
                    messages.push(ChatMessage::user(text.clone()));
                    count += 1;
                }
                AgentItem::Assistant(text)
                    if !text.trim().is_empty() && text != "…" && text != "Using tool..." =>
                {
                    messages.push(ChatMessage::assistant(text.clone()));
                    count += 1;
                }
                _ => {}
            }
            if count > 20 {
                let drain = messages.len().saturating_sub(21);
                if drain > 1 {
                    messages.drain(1..1 + drain);
                }
                break;
            }
        }
        messages
    }

    pub(super) fn render_agent_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let running = self.agent.run_state == AgentRunState::Running;
        let items = self.agent.items.clone();
        let input = self.agent.input.clone();
        let weak = cx.entity().downgrade();
        let current_model = self
            .settings
            .ai
            .chat_model
            .clone()
            .unwrap_or_else(|| "Server default".to_string());
        let models = self.agent.models.clone();
        let models_loading = self.agent.models_loading;

        v_flex()
            .size_full()
            .bg(theme.background)
            .border_l_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Agent"),
                    )
                    .child(
                        Button::new("agent-model")
                            .ghost()
                            .xsmall()
                            .label(if models_loading {
                                "Loading models...".to_string()
                            } else {
                                current_model.clone()
                            })
                            .dropdown_menu({
                                let weak = weak.clone();
                                let models = models.clone();
                                let current_model = current_model.clone();
                                move |mut menu, _window, _cx| {
                                    let pick = weak.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new("Server default")
                                            .checked(current_model == "Server default")
                                            .on_click(move |_, _window, cx| {
                                                _ = pick.update(cx, |this, cx| {
                                                    this.set_agent_chat_model(None, cx)
                                                });
                                            }),
                                    );
                                    for model in &models {
                                        let pick = weak.clone();
                                        let model_name = model.clone();
                                        let checked = current_model == model_name;
                                        menu = menu.item(
                                            PopupMenuItem::new(model_name.clone())
                                                .checked(checked)
                                                .on_click(move |_, _window, cx| {
                                                    _ = pick.update(cx, |this, cx| {
                                                        this.set_agent_chat_model(
                                                            Some(model_name.clone()),
                                                            cx,
                                                        )
                                                    });
                                                }),
                                        );
                                    }
                                    let refresh = weak.clone();
                                    menu.separator().item(
                                        PopupMenuItem::new("Refresh models").on_click(
                                            move |_, window, cx| {
                                                _ = refresh.update(cx, |this, cx| {
                                                    this.refresh_agent_models(window, cx)
                                                });
                                            },
                                        ),
                                    )
                                }
                            }),
                    )
                    .child(
                        Button::new("agent-new-chat")
                            .ghost()
                            .xsmall()
                            .label("New Chat")
                            .on_click({
                                let weak = weak.clone();
                                move |_, window, cx| {
                                    _ = weak.update(cx, |this, cx| {
                                        this.new_agent_chat(&NewAgentChat, window, cx)
                                    });
                                }
                            }),
                    )
                    .child(
                        Button::new("agent-stop")
                            .ghost()
                            .xsmall()
                            .label("Stop")
                            .disabled(!running)
                            .on_click({
                                let weak = weak.clone();
                                move |_, window, cx| {
                                    _ = weak.update(cx, |this, cx| {
                                        this.stop_agent_action(&StopAgent, window, cx)
                                    });
                                }
                            }),
                    ),
            )
            .child(
                div()
                    .id("agent-transcript")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .py_2()
                    .child(
                        v_flex().gap_2().children(
                            items
                                .into_iter()
                                .enumerate()
                                .map(|(i, item)| render_agent_item(i, item, cx)),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&input).small().disabled(running)),
                    )
                    .child(
                        Button::new("agent-send")
                            .primary()
                            .xsmall()
                            .label(if running { "Running..." } else { "Send" })
                            .disabled(running)
                            .on_click({
                                let weak = weak.clone();
                                move |_, window, cx| {
                                    _ = weak
                                        .update(cx, |this, cx| this.send_agent_prompt(window, cx));
                                }
                            }),
                    ),
            )
    }
}

fn render_agent_item(index: usize, item: AgentItem, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (label, body, color) = match item {
        AgentItem::User(text) => ("You".to_string(), text, theme.foreground),
        AgentItem::Assistant(text) => (
            "Agent".to_string(),
            if text.is_empty() { "…".into() } else { text },
            theme.foreground,
        ),
        AgentItem::Tool {
            name,
            summary,
            detail,
            ok,
        } => (
            format!("tool: {name}"),
            if detail.is_empty() {
                summary
            } else {
                format!("{summary}\n{detail}")
            },
            if ok {
                theme.muted_foreground
            } else {
                theme.danger
            },
        ),
        AgentItem::Error(text) => ("Error".to_string(), text, theme.danger),
        AgentItem::Status(text) => ("Status".to_string(), text, theme.muted_foreground),
    };
    v_flex()
        .id(("agent-item", index))
        .w_full()
        .gap_1()
        .p_2()
        .rounded(px(6.))
        .bg(theme.muted.opacity(0.25))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .text_sm()
                .text_color(color)
                .whitespace_normal()
                .child(body),
        )
        .into_any_element()
}

#[derive(Debug)]
enum AgentRunError {
    Cancelled,
    Failed(String),
}

struct AgentTurnRequest {
    client: crate::llm::Client,
    root: PathBuf,
    show_hidden: bool,
    mode: ToolMode,
    messages: Vec<ChatMessage>,
    cancel: Arc<AtomicBool>,
    assistant_index: usize,
}

async fn run_agent_turn(
    this: WeakEntity<Workspace>,
    mut cx: gpui::AsyncWindowContext,
    request: AgentTurnRequest,
) -> Result<ToolMode, AgentRunError> {
    let AgentTurnRequest {
        client,
        root,
        show_hidden,
        mut mode,
        mut messages,
        cancel,
        assistant_index,
    } = request;
    let tools = agent::tool_definitions();
    let mut steps = 0usize;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AgentRunError::Cancelled);
        }
        steps += 1;
        if steps > 8 {
            return Err(AgentRunError::Failed(
                "Agent stopped after too many tool steps.".into(),
            ));
        }

        let use_tools = mode == ToolMode::Native;
        let mut streamed = 0usize;
        let result = client
            .chat_stream(&messages, if use_tools { &tools } else { &[] }, |event| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let crate::llm::stream::SseEvent::Chunk(chunk) = event {
                    for choice in &chunk.choices {
                        if let Some(content) = &choice.delta.content {
                            if content.is_empty() {
                                continue;
                            }
                            let delta = content.clone();
                            streamed += delta.len();
                            _ = this.update(&mut cx, |workspace, cx| {
                                if let Some(AgentItem::Assistant(text)) =
                                    workspace.agent.items.get_mut(assistant_index)
                                {
                                    if text == "…" {
                                        text.clear();
                                    }
                                    text.push_str(&delta);
                                    // Coalesce notifications a bit.
                                    if streamed < 64 || streamed.is_multiple_of(48) {
                                        cx.notify();
                                    }
                                }
                            });
                        }
                    }
                }
            })
            .await;
        // Ensure final streamed content is painted.
        _ = this.update(&mut cx, |workspace, cx| {
            if workspace.agent.items.get(assistant_index).is_some() {
                cx.notify();
            }
        });

        if cancel.load(Ordering::Relaxed) {
            return Err(AgentRunError::Cancelled);
        }

        let accumulated = match result {
            Ok(acc) => acc,
            Err(err) => {
                if mode == ToolMode::Native && agent::looks_like_tool_unsupported(&err) {
                    mode = ToolMode::Prompted;
                    if let Some(first) = messages.first_mut() {
                        *first = ChatMessage::system(agent::system_prompt(&root, mode));
                    }
                    _ = this.update(&mut cx, |workspace, cx| {
                        workspace.agent.items.push(AgentItem::Status(
                            "Model/server rejected tool calls; falling back to prompted tool mode."
                                .into(),
                        ));
                        if let Some(AgentItem::Assistant(text)) =
                            workspace.agent.items.get_mut(assistant_index)
                        {
                            text.clear();
                        }
                        cx.notify();
                    });
                    continue;
                }
                return Err(AgentRunError::Failed(format_llm_error(&err)));
            }
        };

        // Native tool calls.
        if !accumulated.tool_calls.is_empty() {
            let mut assistant_msg = ChatMessage::assistant(accumulated.text.clone());
            let tool_calls = accumulated
                .tool_calls
                .iter()
                .map(|c| crate::llm::ToolCall {
                    id: if c.id.is_empty() {
                        format!("call_{}", c.name)
                    } else {
                        c.id.clone()
                    },
                    kind: "function".into(),
                    function: crate::llm::FunctionCall {
                        name: c.name.clone(),
                        arguments: c.arguments.clone(),
                    },
                })
                .collect::<Vec<_>>();
            assistant_msg.tool_calls = Some(tool_calls);
            messages.push(assistant_msg);

            for call in &accumulated.tool_calls {
                if cancel.load(Ordering::Relaxed) {
                    return Err(AgentRunError::Cancelled);
                }
                let name = call.name.clone();
                let args = call.arguments.clone();
                let root2 = root.clone();
                let result = std::thread::spawn(move || {
                    agent::execute_tool(&name, &args, &root2, show_hidden)
                })
                .join()
                .unwrap_or_else(|_| agent::ToolResult {
                    ok: false,
                    name: "tool".into(),
                    summary: "tool panicked".into(),
                    content: "error: tool panicked".into(),
                });

                let summary = result.summary.clone();
                let detail = if result.ok {
                    String::new()
                } else {
                    result.content.clone()
                };
                let ok = result.ok;
                let name2 = result.name.clone();
                let content = result.content.clone();
                _ = this.update(&mut cx, |workspace, cx| {
                    workspace.agent.items.push(AgentItem::Tool {
                        name: name2.clone(),
                        summary: summary.clone(),
                        detail,
                        ok,
                    });
                    cx.notify();
                });
                messages.push(ChatMessage {
                    role: "tool".into(),
                    content: Some(content),
                    tool_calls: None,
                });
                if messages.len() > 24 {
                    let keep_system = messages.first().cloned();
                    let tail = messages.split_off(messages.len().saturating_sub(16));
                    messages.clear();
                    if let Some(system) = keep_system {
                        messages.push(system);
                    }
                    messages.extend(tail);
                }
            }
            continue;
        }

        // Prompted mode JSON tool-call fallback.
        if mode == ToolMode::Prompted
            && let Some(call) = agent::parse_prompted_tool_call(&accumulated.text)
        {
            _ = this.update(&mut cx, |workspace, cx| {
                if let Some(AgentItem::Assistant(text)) =
                    workspace.agent.items.get_mut(assistant_index)
                {
                    *text = "Using tool...".into();
                }
                cx.notify();
            });
            messages.push(ChatMessage::assistant(accumulated.text.clone()));
            let name = call.name.clone();
            let args = call.arguments.clone();
            let root2 = root.clone();
            let result =
                std::thread::spawn(move || agent::execute_tool(&name, &args, &root2, show_hidden))
                    .join()
                    .unwrap_or_else(|_| agent::ToolResult {
                        ok: false,
                        name: "tool".into(),
                        summary: "tool panicked".into(),
                        content: "error: tool panicked".into(),
                    });
            let summary = result.summary.clone();
            let detail = if result.ok {
                String::new()
            } else {
                result.content.clone()
            };
            let ok = result.ok;
            let name2 = result.name.clone();
            let content = result.content.clone();
            _ = this.update(&mut cx, |workspace, cx| {
                workspace.agent.items.push(AgentItem::Tool {
                    name: name2.clone(),
                    summary,
                    detail,
                    ok,
                });
                if let Some(AgentItem::Assistant(text)) =
                    workspace.agent.items.get_mut(assistant_index)
                {
                    text.clear();
                }
                cx.notify();
            });
            messages.push(ChatMessage::user(format!(
                "Tool result for {name2}:\n{content}\n\nNow answer the user's request using this result."
            )));
            continue;
        }

        let final_text = accumulated.text.trim().to_string();
        _ = this.update(&mut cx, |workspace, cx| {
            if let Some(AgentItem::Assistant(text)) = workspace.agent.items.get_mut(assistant_index)
            {
                *text = if final_text.is_empty() {
                    "(No response from model.)".into()
                } else {
                    final_text
                };
            }
            cx.notify();
        });
        return Ok(mode);
    }
}

fn format_llm_error(err: &LlmError) -> String {
    match err {
        LlmError::Config(msg) => format!("AI config error: {msg}"),
        LlmError::Unreachable(msg) => format!(
            "AI server unreachable: {msg}. Check Settings > AI endpoint/port and that the local model server is running."
        ),
        LlmError::Timeout => "AI request timed out. The local model may still be loading or too slow; try again or increase the timeout.".into(),
        LlmError::HttpStatus { status, body } => format!(
            "AI HTTP {status}: {body}. Check the selected model is loaded and the endpoint matches the server (Ollama/llama.cpp/LM Studio)."
        ),
        LlmError::Protocol(msg) => format!("AI protocol error: {msg}"),
        LlmError::Cancelled => "AI request cancelled.".into(),
    }
}
