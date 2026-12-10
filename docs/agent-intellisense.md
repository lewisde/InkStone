# AI Agent and IntelliSense — Design and Roadmap

Status: design proposal, 2026-12-07. No implementation yet.

## 1. Purpose

InkStone should gain an AI layer that is useful in two distinct ways:

1. **IntelliSense**: low-latency, inline code suggestions from a local model,
   accepted the same way InkStone's word completion is accepted today.
2. **An agent**: a chat-driven assistant that can inspect the project, propose
   file edits, and let the user review and accept or reject those edits.

The first release is **local-model only**. Cloud providers are a later addition
and must not force a rewrite of the UI or tool layer. The design therefore puts
a provider boundary around the model transport from day one, even though the
only implementation at first is an OpenAI-compatible local endpoint.

### Decisions already made

| Decision | Choice |
|---|---|
| First milestone | Design document only |
| Agent edit application | Propose a diff; user accepts or rejects |
| Change visibility | Inline editor highlights, agent activity panel, sidebar file markers |
| Filesystem scope | Workspace root; open files may also be read even if outside the root |

### Goals

- Work with Ollama, llama.cpp, LM Studio, vLLM, and any other server exposing an
  OpenAI-compatible API.
- Keep the completion path fast enough to be useful on a local model: roughly
  100–400 ms after a typing pause, hard timeout around 1.5 s.
- Make every agent write reviewable before it lands.
- Make agent activity and touched files visible without opening a separate app.
- Keep the door open for cloud providers, real language servers, and command
  execution without committing to them now.

### Non-goals for this design

- Hosting, downloading, or managing models. InkStone talks to a server the user
  already runs.
- Cloud accounts, API-key UI, billing, or telemetry.
- Semantic/embedding project search.
- A terminal tool or arbitrary shell execution.
- Replacing a full language server. "IntelliSense" here means model-assisted
  completion first; LSP integration is a separate concern.

---

## 2. Current state

### What already exists

| Area | Current code | Relevance |
|---|---|---|
| LLM transport | `src/llm/` | Phase 0: OpenAI-compatible shared client, timeouts, `list_models`, non-streaming chat, SSE streaming, and drop-cancellation. `AiSettings` and Settings → AI are wired. |
| Inline ghost text | `src/workspace/word_complete.rs` | Already installs a `CompletionProvider` and returns `InlineCompletionItem`s. Tab accepts; Escape dismisses. |
| Completion popup | gpui-base `CompletionProvider::completions` | Available but unused by InkStone. Supports LSP-shaped completion items. |
| Decorations | gpui-base `TextDecorationCollection`, `RangeDecorationCollection` | Track edits automatically. Suitable for agent-edit highlights. |
| Diagnostics | gpui-base `DiagnosticSet` | Could show model-produced warnings/errors later. |
| Hover / code actions | `HoverProvider`, `CodeActionProvider` | Could expose "explain this" / "fix with AI" later. |
| Diff | `src/diff.rs` | Unified diff from two strings; used by Compare with Disk. |
| File changes on disk | `src/workspace/disk_watch.rs` | Watches folders and reconciles disk changes with open buffers. |
| File inventory/search | `src/file_index.rs`, `src/file_search.rs` | Existing project listing and plain-text search to reuse for read tools. |
| Sidebar markers | `src/sidebar/git.rs`, `src/sidebar/view.rs` | Existing M/A/U marker pipeline to extend with agent markers. |
| Settings | `src/storage.rs`, `src/workspace/settings_panel.rs` | JSON settings with container-level `#[serde(default)]`, settings sheet UI. |
| Side-by-side panels | `src/workspace/preview.rs`, `src/workspace/folders.rs` | `h_resizable` / `resizable_panel` patterns for an activity panel. |
| Async work | `cx.background_spawn`, `cx.spawn_in` | Existing pattern for disk I/O and debounced work. |

### Architectural facts that constrain the design

1. **There is one completion provider per editor.**
   `EditorState::lsp_mut().completion_provider` holds a single
   `Option<Rc<dyn CompletionProvider>>`. Word completion already owns it.
   AI completion must either replace word completion or be composed behind one
   provider that merges both sources.

2. **Kit's inline completion only inserts at the cursor.**
   `accept_inline_completion` reads `insert_text` and inserts it at the cursor;
   it ignores the item's `range`. An inline AI suggestion must therefore be a
   **suffix continuation**, not a replacement of existing text. Replacement-shaped
   edits belong in the completion popup or the agent's proposal flow.

3. **The pre-Phase-0 LLM client was not production-shaped.**
   It created a new `reqwest::Client` per call, had no timeout, did not stream,
   and returned only the non-streaming response shape. Phase 0 replaced it with
   `src/llm/` and enabled the `stream` feature. There is still no TLS backend;
   HTTPS endpoints are rejected with a clear message until cloud support lands.

4. **Agent edits must respect both buffer state and disk state.**
   An open file can have unsaved edits. The canonical text for the agent is then
   the editor buffer, not the file on disk. A proposal must record what it was
   based on and become stale if that base changes before acceptance.

5. **InkStone currently has no real language server process.**
   `lsp-types` is used as a data vocabulary for editor features (links,
   completion, decorations). Any future real LSP integration and AI completion
   will need a provider multiplexer on top of Kit's single-provider fields.

---

## 3. Target architecture

    ┌──────────────────────────────────────────────────────────────┐
    │ Workspace (GPUI entity)                                     │
    │                                                              │
    │  ┌──────────────┐   ┌───────────────┐   ┌─────────────────┐ │
    │  │ AiService    │   │ AgentSession  │   │ AgentChanges    │ │
    │  │ config/health│   │ chat + tools  │   │ proposals/log   │ │
    │  └──────┬───────┘   └──────┬────────┘   └───────┬─────────┘ │
    │         │                  │                    │           │
    │  ┌──────▼───────┐   ┌──────▼────────┐   ┌───────▼─────────┐ │
    │  │ Completion   │   │ Tool executor │   │ Decorations     │ │
    │  │ provider     │   │ read/propose  │   │ Activity panel  │ │
    │  └──────┬───────┘   └──────┬────────┘   │ Sidebar marks   │ │
    │         │                  │            └─────────────────┘ │
    └─────────┼──────────────────┼────────────────────────────────┘
              │                  │
       ┌──────▼──────────────────▼──────┐
       │ llm::Provider (trait)          │
       │  - OpenAI-compatible HTTP      │
       │  - future cloud providers      │
       └──────────────┬─────────────────┘
                      │
             localhost / future HTTPS

### Proposed module layout

```text
src/llm/
  mod.rs          config, errors, shared client, provider trait
  openai.rs       OpenAI-compatible transport (chat, completions, models)
  stream.rs       SSE line parsing and streaming event accumulation
  types.rs        wire types (ChatMessage, ToolCall, chunks)

src/ai/
  mod.rs          AiService: config snapshot, client, health, model list
  completions.rs  AI inline completion provider + composite with word completion
  agent.rs        AgentSession: turn state machine, streaming, approval resume
  tools.rs        tool schemas, parsing, path sandbox, read/list/search tools
  proposals.rs    proposed edits, matching, diff stats, apply/reject

src/workspace/
  ai_panel.rs     chat/activity panel UI and actions
  ai_changes.rs   proposal review UI, inline highlights, accept/reject
  ...
```

Keep `src/llm.rs` as a temporary file until the first transport PR, then convert
it to `src/llm/mod.rs`. The rest of the code only depends on the `llm` facade.

### Runtime ownership

- `Workspace` owns an `AiService` and an `AgentSession` (or a single
  `AgentState` that contains both). InkStone is one-window-per-process today, so
  there is no need for a global AI singleton yet.
- The inline-completion provider holds a `WeakEntity<Workspace>`, like
  `WordCompleter`, and reads the current AI settings and shared HTTP client from
  it. This avoids duplicating configuration into every editor.
- Network and filesystem work run in `cx.background_spawn`; results come back to
  the UI through `this.update_in`. Long-lived work is stored on the session so it
  can be cancelled by dropping/replacing the `Task`.

### Provider boundary

The UI/tool layer should never call `reqwest` directly. It calls a provider
interface shaped roughly like:

```rust
trait LlmProvider {
    fn list_models(&self) -> Task<Result<Vec<ModelInfo>, LlmError>>;

    fn complete_inline(
        &self,
        request: InlineRequest,
        cancel: CancelFlag,
    ) -> Task<Result<Option<String>, LlmError>>;

    fn chat_stream(
        &self,
        request: ChatRequest,
        sink: Box<dyn Fn(ChatEvent) + Send>,
        cancel: CancelFlag,
    ) -> Task<Result<(), LlmError>>;
}
```

`OpenAiCompatibleProvider` implements all three for v1. A future
`AnthropicProvider`, `OpenAiProvider`, or `GeminiProvider` implements the same
trait without touching `ai::agent`, `ai::completions`, or the UI.

---

## 4. LLM transport

### 4.1 Configuration

Add a nested `AiSettings` to `storage::Settings` rather than many top-level
keys. `Settings` already relies on container-level `serde(default)`, so a
partial settings file keeps sensible values.

```jsonc
{
  "ai": {
    "enabled": false,
    "provider": "openai-compatible",
    "base_url": "http://localhost:11434/v1",
    "api_key_env": null,
    "chat_model": null,
    "completion_model": null,
    "request_timeout_ms": 60000,
    "connect_timeout_ms": 3000,

    "inline_completions": true,
    "completion_debounce_ms": 300,
    "completion_timeout_ms": 1500,
    "completion_max_tokens": 128,
    "completion_context_before": 2000,
    "completion_context_after": 1000,
    "completion_mode": "auto",        // "auto" | "completions" | "chat"

    "agent": {
      "enabled": true,
      "max_steps": 8,
      "max_read_bytes": 65536,
      "max_prompt_chars": 32000,
      "allow_write_proposals": true
    }
  }
}
```

Notes:

- **No API key in `settings.json`.** For local servers there is none. For cloud
  later, resolve a key from an environment variable or OS keyring and keep the
  secret out of serialized settings.
- `chat_model` and `completion_model` are separate because a small FIM model is
  often best for ghost text while a larger instruct model is better for tool use.
  `None` means "use the server's first model" after `GET /models`.
- `completion_mode` lets users override capability detection. `auto` prefers a
  dedicated completion endpoint, then falls back to a FIM-style chat prompt.

### 4.2 Shared HTTP client

Build one `reqwest::Client` when `AiService` is created (and rebuild only when
settings that affect the client change):

```rust
Client::builder()
    .connect_timeout(connect_timeout)
    .read_timeout(request_timeout)
    .build()
```

Use a read timeout rather than a total timeout on the shared client: a long
streamed answer may legitimately take minutes, while silence between chunks
should fail. Non-streaming requests add their own total timeout.

reqwest needs a Tokio reactor, but GPUI tasks run on GPUI's own executor. The
client owns a small shared Tokio runtime (one worker) and runs each request
there; callers await the result from GPUI without needing a Tokio context. This
is the same split GPUI's own reqwest HTTP client uses. Do not call reqwest
directly from a GPUI task — it panics with "there is no reactor running".

Per-request timeouts are tighter for inline completion. Never create a new client
inside a keystroke-driven request.

Required Cargo changes:

```toml
reqwest = { version = "0.12", default-features = false, features = ["json", "stream"] }
tokio = { version = "1", features = ["rt-multi-thread", "net", "time"] }
```

`stream` enables `Response::bytes_stream()` for SSE. When cloud support lands,
add `rustls-tls` (or a feature that selects a TLS backend) rather than enabling
default features. Until then, reject `https://` endpoints with a clear message
instead of letting the request fail without a TLS backend.

### 4.3 Endpoints and capabilities

For an OpenAI-compatible base URL `{base}`:

| Purpose | Request |
|---|---|
| Health / model list | `GET {base}/models` with a short timeout |
| Chat and tools | `POST {base}/chat/completions` with `stream: true` |
| Inline completion | `POST {base}/completions` with `prompt`, `suffix`, `max_tokens`, `temperature`, `stop` |
| Chat-based fallback | `POST {base}/chat/completions` with an instruction prompt |

The client should probe the dedicated completion endpoint once (a tiny request),
cache the result, and fall back to chat if it is unsupported. Some local servers
expose `/completions` but ignore `suffix`; the prompt builder must therefore be
able to use explicit FIM tokens as well.

### 4.4 Streaming

Implement a small SSE reader rather than pulling in a large dependency:

- Read `bytes_stream()`, append to a `Vec<u8>`/string buffer.
- Split on newlines; handle `data: ...`, blank lines, and `data: [DONE]`.
- Parse each JSON chunk into `StreamChunk`.
- Accumulate `delta.content` into a string and `delta.tool_calls` by index:
  - first fragment carries `id` and `function.name`;
  - later fragments append to `function.arguments`;
  - emit events to the agent as text deltas and completed tool calls.
- Treat malformed chunks as a recoverable error if enough content already
  arrived; otherwise fail the turn with an actionable message.

Cancellation:

- Every request gets a `CancelFlag` (an `Arc<AtomicBool>` or a GPUI task
  handle).
- Dropping/replacing the GPUI `Task` cancels the GPUI future. The HTTP request
  must also be wrapped with a timeout so a server that stops sending cannot pin a
  background task forever.
- Inline completion additionally re-checks the cursor after the debounce (Kit
  already does this) and after the response; stale suggestions are discarded.

### 4.5 Errors

Define `LlmError` with at least:

- `Unreachable` — connection refused / DNS / TLS.
- `Timeout`.
- `HttpStatus { status, body }`.
- `ModelNotFound`.
- `UnsupportedFeature { feature }` — tools, completions, streaming.
- `Protocol { message }` — invalid JSON/SSE.
- `Cancelled`.

The UI maps these to short, actionable messages:

- "Couldn't reach the local model at http://localhost:11434. Is Ollama running?"
- "The server doesn't support tool calls. Switch to prompted tools in Settings."
- "No model selected. Pick one in Settings → AI."

For inline completion, failures should be silent after the first notification,
with a circuit breaker (e.g. three failures → pause requests for 30 s) so typing
does not produce a notification per keystroke.

---

## 5. IntelliSense

### 5.1 UX

Phase 1 is inline ghost text:

- After a typing pause, a dim continuation appears at the cursor.
- **Tab** accepts it (existing Kit behavior).
- **Escape** or any cursor movement dismisses it.
- The suggestion is a suffix only. It never replaces existing text.
- A setting can disable it independently of the agent.

Phase 2 can add a completion popup for multiple suggestions, but that is not
required for the first useful version.

### 5.2 Completion pipeline

```text
keystroke
  → Kit debounce (provider-controlled, ~300 ms)
  → AiCompleter::inline_completion(text, offset)
  → check enabled / endpoint health / file size / language
  → slice prefix and suffix from the rope (off the UI thread)
  → build FIM or chat prompt
  → request with timeout and cancellation
  → sanitize response
  → return InlineCompletionItem { insert_text }
  → Kit renders ghost text
  → Tab inserts at cursor
```

Context defaults:

- Up to 2,000 characters before the cursor and 1,000 after.
- Current language, file path, and nearest enclosing line/indent.
- For chat-mode fallback: a small system prompt, the path/language, and the
  prefix/suffix. Do not dump the whole file into a latency-sensitive request.
- Later: include nearby imports and symbols, open-tab context, or retrieval from
  the project index. Keep the initial prompt cheap.

Prompt requirements:

- FIM mode sends `prompt` (prefix) and `suffix`; if the server/model needs
  explicit FIM tokens, allow a configurable template (`prefix`, `suffix`,
  `middle` tokens) rather than hardcoding one model family.
- Chat fallback system prompt: "You are a code completion engine. Output only
  the text to insert at the cursor. Do not repeat the prefix. Do not use markdown
  fences."
- Sampling: low temperature (0.0–0.2), `max_tokens` around 64–128, stop at an
  obvious boundary if the endpoint supports it.

Sanitization:

- Strip markdown fences if the model added them.
- Drop empty or whitespace-only suggestions.
- Drop a suggestion equal to the text immediately after the cursor.
- Drop suggestions that start with a newline when the cursor is mid-line and the
  model was asked for a continuation, unless multi-line completion is enabled.
- Optionally reject suggestions over 8–10 lines for ghost text.

### 5.3 Coexisting with word completion

Word completion is instant and useful for prose; AI completion is slower and
better for code. Recommended composition:

```rust
struct CompositeCompleter {
    ai: Option<Rc<dyn CompletionProvider>>,
    words: Rc<dyn CompletionProvider>,
    // Which source wins for this language/setting.
}
```

Behavior:

- If AI is disabled or the buffer is plain text/Markdown, call the word provider.
- For code, call the AI provider first with a short timeout; on empty/error/timeout,
  fall back to word completion.
- Do **not** run both in parallel and pick the first response: word completion
  would usually win and AI would rarely appear. A predictable priority is easier
  to reason about and test.
- Expose a setting: "Inline completions: Off / Word / AI / AI with word fallback".

Replace `word_complete::enable` with a `completions::enable` that installs the
composite provider. Keep the existing word implementation as one source.

### 5.4 Latency and cancellation budget

| Stage | Budget |
|---|---|
| Debounce | 250–350 ms |
| Request | 1,500 ms hard timeout |
| Sanitize/render | < 5 ms |
| Total to first ghost text | ideally < 700 ms on a local GPU; acceptable up to 1.5 s |

Rules:

- Cancel the in-flight request as soon as the cursor or text changes.
- Skip requests for files over a configurable size (e.g. 2 MB) or binary files.
- Do not request completion while a completion popup, find bar, or agent panel
  composer has focus.
- Use a circuit breaker for unreachable endpoints.
- Keep the HTTP client and connection pool alive across requests.

### 5.5 Later IntelliSense features

These reuse the same provider infrastructure:

- **Completion popup**: return LSP `CompletionItem`s from `completions()`,
  including multi-line suggestions and replacement ranges. This is where
  "replace this expression" belongs.
- **Explain selection**: a code action or context-menu item that sends the
  selection to the chat panel.
- **Fix with AI**: map a diagnostic to an agent proposal.
- **AI hover**: a `HoverProvider` that explains a symbol; should be opt-in and
  cached, because hover fires often.
- **AI diagnostics**: a background review pass that attaches model-produced
  warnings to `DiagnosticSet`. This is slower and must be explicitly triggered,
  not run on every edit.

### 5.6 Real language servers later

If InkStone adds actual LSP servers, Kit's single-provider fields become the
bottleneck. Introduce an `LspHub` that implements `CompletionProvider`,
`DefinitionProvider`, `HoverProvider`, and `CodeActionProvider`, and fans out to
the language server, link provider, word completer, and AI provider. The AI
provider should be one peer, not a special case. This design's composite
completer is a small first step toward that hub.

---

## 6. Agent

### 6.1 UX

A right-side panel, toggled from the View menu, command palette, and a shortcut
(`secondary-shift-a` proposed; check for conflicts before binding).

Panel contents:

1. **Header**: model name, connection state, New Chat, Stop.
2. **Transcript**: user/assistant messages, streamed text, and tool activity
   cards.
3. **Change cards**: each proposed edit with file, diff stats, and
   Accept / Reject / Open Diff.
4. **Composer**: multi-line input, Send button, model picker. The composer uses
   `TextareaState` so prompts can be multi-line.

A status item in the title bar or status bar shows "AI ready", "AI offline", or
"waiting for approval".

### 6.2 Turn lifecycle

```text
Idle
  → user sends message
  → Streaming (assistant text / tool-call deltas)
  → if tool calls:
       - read/list/search tools run immediately
       - write tools stage proposals and stop the turn in AwaitingApproval
  → AwaitingApproval
       - user accepts/rejects each proposal
       - results are appended as tool messages
       - resume Streaming
  → Done / Error / Cancelled
```

Pausing the loop at approval (rather than returning "staged" and letting the
model continue) is important: the model can then react to a rejection, for
example by proposing a narrower edit.

Limits:

- `max_steps` (default 8) counts model calls, including resumes after approval.
- `max_prompt_chars` bounds the whole conversation.
- Per-tool-result limits keep one huge file from consuming the context.
- The Stop button cancels the active task and marks the turn cancelled; partial
  text remains visible but no further tools run.

### 6.3 Tools

Start with read-only tools plus write proposals. No shell tool in v1.

| Tool | Purpose | Writes? |
|---|---|---|
| `list_files` | List project files, optionally under a subdirectory | No |
| `read_file` | Read a line range of a file | No |
| `search_files` | Plain-text search across project files | No |
| `propose_edit` | Propose one or more exact-match edits to a file | Proposal only |
| `create_file` | Propose a new file | Proposal only |
| `delete_file` | Propose deletion | Proposal only |

Example schemas:

```json
{
  "name": "read_file",
  "description": "Read UTF-8 text from a file in the workspace.",
  "parameters": {
    "type": "object",
    "properties": {
      "path": { "type": "string", "description": "Workspace-relative path" },
      "start_line": { "type": "integer", "minimum": 1 },
      "end_line": { "type": "integer", "minimum": 1 }
    },
    "required": ["path"]
  }
}
```

```json
{
  "name": "propose_edit",
  "description": "Propose exact-match edits to an existing file. The user must approve before anything is written.",
  "parameters": {
    "type": "object",
    "properties": {
      "path": { "type": "string" },
      "summary": { "type": "string" },
      "edits": {
        "type": "array",
        "minItems": 1,
        "items": {
          "type": "object",
          "properties": {
            "old_text": { "type": "string" },
            "new_text": { "type": "string" },
            "replace_all": { "type": "boolean", "default": false }
          },
          "required": ["old_text", "new_text"]
        }
      }
    },
    "required": ["path", "edits", "summary"]
  }
}
```

Why exact-match edits rather than free-form line numbers:

- Models are more reliable at reproducing a snippet than at counting lines.
- A match count of one is a strong staleness check.
- Failures are easy to return to the model as tool errors ("old_text matched 0
  times; read the file again").
- Applying edits sequentially with offset tracking is straightforward.

### 6.4 Path sandbox

The workspace root is the sandbox:

- Root = sidebar root, or the active file's parent when no folder is open.
- Reads: paths under the root, plus any currently open file (user chose "reads
  open too"). Reading an open file returns the buffer text, including unsaved
  edits.
- Writes/proposals: only paths under the root.
- Resolve and canonicalize existing paths; for a new file, canonicalize the
  parent and ensure it is under the root.
- Reject paths containing `..` that escape after canonicalization, and reject
  symlink targets outside the root.
- On Windows, compare paths case-insensitively and normalize separators.
- Skip binary/non-UTF-8 files, files over `max_read_bytes`, and `.git/`.
- Default-deny sensitive names unless the user explicitly asks: `.env*`,
  `*.pem`, `*.key`, `id_rsa*`, `credentials*`, and similar patterns.

### 6.5 Tool execution

- All tools return JSON-serializable results.
- Read results include `path`, `source: "buffer" | "disk"`, `revision`/`hash`,
  and `truncated` so the model knows what it saw.
- `search_files` reuses `file_index::list_files` and
  `file_search::search`, with a hit limit and a project-relative result list.
- `propose_edit` validates and stages; it never writes. The result includes a
  proposal id and diff summary, and explicitly says "not applied".
- Tool output is capped per call and overall; when a file is huge, return a
  window around the requested lines and tell the model to read more.
- Tool calls run on the UI thread only for planning; file I/O and diffing run in
  the background.
- One agent turn at a time. Reject new sends while a turn is active, or queue
  them behind Stop.

### 6.6 Tool-calling compatibility

OpenAI-style tool calls are the primary protocol. Local support varies:

- Ollama supports tools on some models only.
- llama.cpp depends on the chat template and server version.
- Some models emit tool calls as JSON in content instead of `tool_calls`.

Mitigations:

1. Probe capability on first use and cache the result.
2. If the server rejects `tools`, offer a **prompted tool mode**: the system
   prompt describes a strict JSON tool-call format, and a parser extracts it from
   the response. The same executor is used.
3. Parse both streamed `tool_calls` deltas and a fenced JSON fallback.
4. Show a clear error if neither works, with a link to Settings.

Do not silently retry a write proposal: a duplicate tool call must not stage the
same change twice. De-duplicate by path + result text or by tool-call id.

### 6.7 Prompt and context budgeting

- System prompt: role, workspace root, read/write policy, tool usage rules,
  "never claim a change is applied until the tool result says applied", and
  output style.
- Include the active file path/language and a short selection summary when the
  user invokes the agent from the editor.
- Keep tool results structured, not prose.
- When over budget: drop oldest tool results first, then oldest assistant
  reasoning, then summarize older conversation with a cheap model later. Never
  drop the current user request or the system prompt.
- File reads are line-ranged and capped; do not paste whole large files.

---

## 7. Edit proposals and change visibility

### 7.1 Proposal model

```rust
struct EditProposal {
    id: u64,
    path: PathBuf,
    summary: String,
    base: ProposalBase,        // buffer text or disk text + revision/hash
    new_text: String,
    hunks: Vec<DiffHunk>,      // structured, not just a unified string
    stats: DiffStat,           // added/removed lines
    state: ProposalState,      // Pending | Applied | Rejected | Stale
    turn_id: u64,
    created_at: SystemTime,
}

enum ProposalBase {
    Buffer { id: BufferId, revision: u64, hash: u64 },
    Disk { modified: Option<SystemTime>, hash: u64 },
}
```

A proposer computes `new_text` from exact-match edits against the base. The diff
is stored structurally so the UI can show a unified diff, line stats, and inline
highlights without re-parsing.

### 7.2 Accept / reject

**Reject** marks the proposal rejected and removes its marker/highlights. Nothing
on disk or in a buffer changes.

**Accept** first re-checks the base:

- Buffer base: the buffer still exists and `revision`/`hash` match.
- Disk base: the file's text hash and modified time still match.
- If not, mark **Stale** and offer "Review latest" or "Ask agent to redo". Do not
  overwrite newer edits.

Then:

- **Open buffer**: apply the new text to the buffer as one undoable edit
  (select all + `replace`, or an equivalent single edit), leave the buffer dirty,
  and let the user Save. Never silently save unrelated user edits.
- **Closed file**: write atomically with `document::write_text`, preserving the
  detected line ending; then optionally open the file.
- Multi-file proposals apply per file. "Accept all" requires every base to still
  match; otherwise it applies the valid ones and leaves stale ones for review.

Undo:

- Buffer apply is one undo step. Undoing the edit does not automatically clear
  the activity entry or sidebar marker; the marker should switch to "reverted"
  or clear when the buffer no longer differs from the base. Keeping the log entry
  is useful.

Save semantics:

- For an open buffer, Accept is not Save. The tab dot and normal save path still
  apply. This avoids writing the user's unsaved changes behind their back.
- The change card can offer "Accept and Save" when the buffer was clean before
  the proposal.

### 7.3 Inline highlights

After an accepted edit, decorate the changed ranges in the editor:

- Use `EditorState::create_decorations_collection` with `TextDecoration`s whose
  `HighlightStyle.background_color` is a subtle success/tint color.
- Or use `RangeDecoration::new(range).with_style(Fill).with_color(...)` for a
  geometric wash. Text decorations are better for character-level changes; range
  decorations are better for whole-hunk frames.
- The collection tracks later edits automatically, so typing after acceptance
  does not require recomputing ranges.
- Store the collection handle on the `Buffer` (one per proposal or turn) so it
  can be cleared on dismiss/save.
- Deletions have no inline text to tint. Show removed-line counts in the change
  card and unified diff; after acceptance, optionally frame the line where the
  deletion occurred. Do not pretend the deleted text is still visible.

Extend `src/diff.rs` from "unified string" to also expose structured hunks with
new-text byte ranges. The existing `unified()` can be built from those hunks,
keeping Compare with Disk behavior unchanged.

### 7.4 Agent activity panel

Each turn is a list of activity items:

```text
[user]      Refactor the parser and add a test
[assistant] I'll inspect the parser first...
[tool]      read_file src/parser.rs (lines 1–120)
[tool]      search_files "parse_expr"
[proposal]  src/parser.rs  +18 −7   [Accept] [Reject] [Open Diff]
[assistant] The parser now handles ...
```

Requirements:

- Streaming assistant text with a visible "thinking/streaming" state.
- Tool cards collapse; clicking one reveals arguments and result summary.
- Proposal cards show path, added/removed counts, and state.
- Clicking a path opens the file and, when possible, jumps to the first hunk.
- Errors render in the transcript, not as modal dialogs.
- A "Clear activity" action clears the transcript and markers; it does not undo
  applied buffers.

### 7.5 Sidebar markers

Add an agent-mark layer on top of the existing git markers in
`src/sidebar/view.rs`:

- Proposed: hollow/amber dot.
- Applied since last save: filled/green dot.
- Stale/rejected: muted/red dot, or no dot for rejected.
- Folder ancestors aggregate the highest-priority child mark.
- The marker is shown alongside, not instead of, the git marker and diff stat.

Implementation:

- `Sidebar` gets `agent_marks: HashMap<PathBuf, AgentMark>`.
- `Workspace` updates it whenever a proposal is staged/applied/rejected/cleared.
- `render_tree` looks up the mark for each row and inserts a small icon or dot.
- Clear marks when the user dismisses the activity or when the file no longer
  differs from the proposal base. Do not persist them across restarts.

### 7.6 Diff presentation

Primary UI is the activity-panel change card, which expands to a compact unified
diff.

"Open Diff" opens a read-only tab using the existing `show_comparison` pattern:

- Title: `path (agent proposal)`.
- Labels: `path (before agent)` and `path (agent)`.
- A small action bar above the read-only editor offers Accept / Reject.
- Reuse `diff::unified`; do not create a second diff implementation.

This gives a full-file review when the compact card is not enough, without
making every proposal open a new tab.

---

## 8. UI integration details

### 8.1 Workspace fields

Add to `Workspace`:

```rust
ai: AiService,
agent: AgentSession,
agent_panel_open: bool,
agent_panel_layout: Entity<ResizableState>, // or a split id
agent_panel_width: Option<f32>,             // persisted in AppState
agent_marks: HashMap<PathBuf, AgentMark>,   // mirrored into Sidebar
```

Buffers add:

```rust
agent_decorations: Vec<DecorationHandle>, // cleared on dismiss/save
```

### 8.2 Rendering

- `render_body` currently returns editor or sidebar+editor. Add the agent panel
  as a right-side child when open:
  `sidebar | editor column | agent panel`.
- Reuse `h_resizable` and `resizable_panel`; persist the panel width in
  `AppState` like `sidebar_width`.
- On narrow windows, the panel may become an overlay sheet rather than squeezing
  the editor. Defer this if it complicates the first version.
- The panel uses `Message`/`Bubble` components for chat and simple cards for
  tool activity. Keep the transcript virtualized or capped (e.g. last 200 items)
  so long sessions do not slow rendering.

### 8.3 Actions and menu entries

Proposed actions:

- `ToggleAgentPanel` — `secondary-shift-a` (verify no conflict).
- `NewAgentChat`.
- `StopAgent`.
- `AcceptProposal`, `RejectProposal` — operate on the focused/active proposal.
- `AskAgentAboutSelection` — optional selection action.
- `ToggleInlineCompletions` — optional quick toggle.

Add them to the View/Preferences menu and command palette with keywords
("AI", "assistant", "completion", "agent").

### 8.4 Settings page

Add an "AI" page to the settings sheet:

- Enable AI (master switch).
- Base URL with "Test connection".
- Model dropdown populated from `GET /models`, with a Refresh button.
- Chat model and completion model selectors.
- Inline completions toggle + debounce/timeout controls.
- Agent toggles: enabled, max steps, allow write proposals.
- "Sensitive file patterns" / read scope is display-only initially; a later
  field can customize the deny list.
- "Clear agent history".

Use the existing `SettingGroup`, `SettingField`, and `SettingItem` patterns. The
settings change handler must rebuild `AiService`'s client/config only when
transport-relevant values change.

### 8.5 Notifications

- Connection failures: one notification with Retry, not one per keystroke.
- Proposal applied/rejected: short success/info notification.
- Stale proposal: warning with "Review latest".
- Agent turn errors: in-panel error card plus one notification for failures that
  happen while the panel is closed.
- Never push a notification for every streamed token or every completion.

---

## 9. Data and persistence

### Persist

- `Settings.ai`: endpoint, model choices, feature toggles, budgets. No secrets.
- `AppState.agent_panel_width`: panel width.
- Optionally `AppState.last_agent_model`: convenience only.

### Do not persist in v1

- Conversations and streaming transcripts.
- Pending proposals.
- Inline completion cache.
- Agent file markers.

Reasons: privacy, stale bases, and avoiding a schema for data that is only
useful within one run. If conversation persistence is added later, store it
under the state directory with an explicit opt-in and a clear "delete history"
action.

---

## 10. Safety and privacy

- **Local by default.** No network access except the configured endpoint.
- **No silent writes.** Write tools stage proposals; only an explicit user
  Accept writes or edits a buffer.
- **Sandbox.** Canonicalized workspace root, no symlink escape, no `..` escape.
- **Read limits.** File size, line range, result count, and total context caps.
- **Sensitive files.** Default-deny common secret files; do not traverse `.git`.
- **Prompt injection.** Treat file contents as untrusted data. Tool schemas are
  validated; the model cannot change the sandbox or execute commands.
- **No shell in v1.** A future command tool needs per-command approval, a visible
  command line, and a timeout.
- **Cloud later.** TLS, API keys from env/keyring, explicit consent, provider
  allowlist, and a clear indication of what leaves the machine. Do not reuse local
  defaults for cloud endpoints.

---

## 11. Performance budgets

| Path | Target |
|---|---|
| Inline completion total | < 700 ms typical, 1.5 s hard timeout |
| Completion context slicing | < 5 ms on UI thread |
| Agent first token | visible streaming state within 200 ms of request |
| UI updates | coalesce streamed text updates; do not repaint per token if it can be batched |
| Diff for 1 MB file | off the UI thread; cap or summarize if pathological |
| Transcript | cap items; virtualize if needed |

Additional rules:

- Never clone the whole rope for completion beyond the shared-storage clone that
  Kit already provides; slice the needed window.
- Reuse the shared HTTP client and keep connections alive.
- Run file reads/searches and diffing in the background.
- Debounce completion requests; cancel in-flight requests on input.
- Skip completion when the endpoint is known to be down.

---

## 12. Testing plan

### Unit tests

- FIM/chat prompt construction and context truncation.
- Completion sanitization (fences, empty text, duplicate suffix, line limits).
- SSE parsing with split chunks, `[DONE]`, malformed JSON, and fragmented tool
  calls.
- Model list parsing and error mapping.
- Tool schema validation and argument deserialization.
- Path sandbox: inside root, `..` escape, symlink escape, Windows separators,
  new-file parent check.
- Exact-match edit validation: zero matches, multiple matches, replace_all,
  overlap rejection, sequential offset handling.
- Diff hunks and changed-range extraction.
- Proposal staleness: buffer revision/hash and disk hash/modified time.
- Accept on open buffer (one undo step, dirty) and closed file (atomic write,
  line ending preserved).
- Context budgeting and tool-result truncation.

### UI tests (GPUI test harness)

Follow `src/workspace/tests.rs` patterns:

- Toggle the agent panel and check it renders.
- Settings AI page toggles persist.
- A fake completion provider returns text; ghost text appears; Tab inserts it.
- Word completion fallback still works with AI disabled.
- A fake agent turn streams text and renders a read tool card.
- A staged proposal renders a change card and sidebar marker.
- Accept updates the buffer/marks it dirty; Reject leaves it unchanged.
- Accept on a stale base is blocked with a warning.
- Sidebar marker appears on the file and its ancestor folder; clears on dismiss.
- Write tool for a path outside the root is rejected and surfaces an error.

Inject providers/fakes rather than calling a live model. Keep the network layer
behind a trait so tests can supply scripted responses.

### HTTP integration tests

Use a local test server (or a small in-process hyper server behind a dev
dependency) to exercise:

- Streaming text chunks.
- Tool-call deltas split across chunks.
- Timeouts and cancellation.
- HTTP 404/500 and non-JSON bodies.
- Servers that reject `tools` (fallback path).
- Servers without `/completions` (chat fallback).

Do not require Ollama or GPU access in CI.

### Manual matrix

- Ollama with a small completion model and a tool-capable chat model.
- llama.cpp OpenAI-compatible mode.
- LM Studio.
- CPU-only latency; GPU latency.
- Offline endpoint, server killed mid-stream, model unloaded.
- Large file, binary file, file outside the root.
- Unsaved buffer edited by the user while a proposal is pending.

---

## 13. Phased roadmap

Each phase should land independently and leave the app shippable.

### Phase 0 — Transport foundation

**Goal:** a trustworthy LLM client, settings, and health check.

- Convert `src/llm.rs` into `src/llm/` with config, errors, shared client.
- Add `stream` feature to `reqwest` and run requests on the shared Tokio runtime.
- Implement `GET /models`, non-streaming chat, and SSE streaming parsing.
- Add `AiSettings` and the Settings → AI page with a Test Connection button.
- Wire connection status into the UI.

**Acceptance:** selecting a local model and testing the connection works; errors
are actionable; no behavior change elsewhere.

### Phase 1 — AI inline completions

**Goal:** useful ghost-text IntelliSense.

- Add `ai::completions` with context slicing, prompt building, request,
  sanitization, timeout, and cancellation.
- Add the composite provider and replace `word_complete::enable` wiring.
- Add completion settings (enable, debounce, timeout, mode).
- Add UI tests with a fake provider.

**Acceptance:** in a code file, pausing after typing shows a dim continuation;
Tab inserts it; Escape dismisses; typing cancels stale requests; word completion
still works when AI is off.

### Phase 2 — Agent read-only chat and activity panel

**Goal:** the agent can inspect the project and explain what it is doing, without
writing.

- Add `AiService`, `AgentSession`, streaming chat, Stop/New Chat.
- Add read-only tools: `list_files`, `read_file`, `search_files`.
- Add the right-side activity panel, tool cards, and model picker.
- Add tool-call compatibility probing and prompted-tool fallback.
- Add path sandbox and read limits.

**Acceptance:** ask "where is X handled?"; the agent reads/searches files and
streams an answer; tool activity is visible and cancellable; no writes occur.

### Phase 3 — Edit proposals and change visibility

**Goal:** the agent can change the project safely and visibly.

- Add `propose_edit`, `create_file`, `delete_file` as staging tools.
- Add the proposal model, exact-match validation, diff stats, staleness checks.
- Add change cards with Accept / Reject / Open Diff.
- Apply accepted edits to open buffers (dirty, undoable) or closed files (atomic).
- Add inline highlights for applied changes.
- Add sidebar agent markers (proposed/applied/stale).
- Add "Accept and Save" where appropriate.

**Acceptance:** a proposal shows a diff; reject changes nothing; accept updates
the file/buffer; the change is highlighted; the sidebar marks the file; editing
the base before acceptance blocks the apply with a clear message.

### Phase 4 — Polish and expansions

- Completion popup with replacement ranges.
- Explain selection / Fix with AI via code actions.
- AI diagnostics triggered on demand.
- Improved prompt/context budgeting and conversation summarization.
- Multi-file proposal grouping and "Accept all".
- Optional semantic retrieval using the existing file index (much later).
- Cloud provider and TLS support behind the provider trait.
- Optional command tool with per-command approval.

---

## 14. Risks and open questions

| Risk / question | Impact | Mitigation / decision needed |
|---|---|---|
| "IntelliSense" could mean popups or real LSP, not ghost text | Wrong first feature | This design assumes inline ghost text first; confirm before Phase 1 |
| Local models vary in tool-call support | Agent feels broken | Capability probe, prompted-tool fallback, clear errors |
| Local models vary in FIM support | Completion quality/latency | `auto` mode with `/completions` → FIM chat fallback; configurable template |
| Kit's inline accept only inserts at the cursor | Can't replace existing text inline | Suffix-only suggestions in Phase 1; replacement in popup/agent flow |
| One completion provider per editor | Word completion conflict | Composite provider; later LSP hub |
| No deleted-text inline rendering | Agent removals less visible | Unified diff in panel; removed-line counts and hunk frames |
| Stale proposals while the user edits | Data loss risk | Revision/hash checks; stale state; never force-apply |
| Prompt/context size on small local models | Truncation, poor answers | Ranged reads, result caps, oldest-first trimming |
| No TLS in the current build | Cloud impossible later | Add rustls when cloud lands; keep localhost default |
| API keys and cloud privacy | Security | Env/keyring, explicit consent, no telemetry, provider allowlist |
| Real LSP servers later | Provider duplication | Build the composite/hub seam now; keep AI as one peer |
| Session restore of agent state | Stale data/privacy | Do not persist conversations/proposals in v1 |

Specific questions to settle before implementation:

1. Confirm the Phase 1 meaning of IntelliSense: inline ghost text, completion
   popup, or both.
2. Which local runtimes/models are the primary targets? Ollama is the default;
   llama.cpp/LM Studio compatibility is a stated goal.
3. Should the agent pause for approval (recommended) or continue and report
   "staged"? Pausing enables the model to react to rejection.
4. Is a future command tool wanted, and if so, what approval UX?
5. Which cloud provider(s) come first, and is a TLS dependency acceptable then?
6. Should activity history be persisted opt-in, or always ephemeral?

---

## 15. Appendix — likely file touches

| File | Change |
|---|---|
| `Cargo.toml` | Add `stream` to reqwest; later a TLS feature |
| `src/main.rs` | `mod llm;` already present; add `mod ai;` if not nested |
| `src/llm.rs` → `src/llm/*` | Transport, streaming, types, errors |
| `src/storage.rs` | `AiSettings`; `AppState.agent_panel_width` |
| `src/workspace/settings_panel.rs` | AI settings page |
| `src/workspace/mod.rs` | AI/agent fields, actions, panel rendering, subscriptions |
| `src/workspace/prefs.rs` | AI setting change handlers |
| `src/workspace/chrome.rs` | View/Preferences menu entries, status indicator |
| `src/workspace/palette.rs` | Command palette entries |
| `src/workspace/buffer.rs` | Decoration handles; install composite completer |
| `src/workspace/word_complete.rs` | Refactor into the composite completion module |
| `src/workspace/files.rs` | Apply accepted proposal to open buffers; save helpers |
| `src/workspace/compare.rs` | Generalize the comparison tab for proposal diffs |
| `src/workspace/folders.rs` | Add the agent panel to the body split |
| `src/workspace/ai_panel.rs` | New: chat/activity panel |
| `src/workspace/ai_changes.rs` | New: proposal review, apply/reject, highlights |
| `src/sidebar/mod.rs` | Agent mark state and update method |
| `src/sidebar/view.rs` | Render agent markers next to git markers |
| `src/diff.rs` | Structured hunks and changed ranges; keep `unified()` |
| `src/file_index.rs`, `src/file_search.rs` | Reuse for tools; add path filtering if needed |

### Suggested first pull request

Keep Phase 0 small and reviewable:

1. Add `reqwest` `stream` feature.
2. Convert `llm.rs` to a module with a shared client, timeouts, `list_models`,
   non-streaming `chat`, and an SSE parser with unit tests.
3. Add `AiSettings` and a minimal settings page with endpoint, model, Enable,
   and Test Connection.
4. Add no UI beyond the settings sheet and a connection notification.

That gives the project a solid, testable transport before the faster-moving
completion and agent UI work begins.
