# Using Aero

[Canvas](#canvas-controls) · [Arrange](#organize-a-canvas) · [Local runs](#run-a-canvas) · [Functions](#reusable-functions) · [Project tools](#project-tools) · [Automation](#automation) · [Coding agents](#defaults-model-routes-and-provider-boundaries) · [Builds](#review-a-build) · [Capture](#sketch-and-capture) · [Dictation](#dictate-a-workflow)

## First launch and Home

The four-step tour lets you pick an appearance and startup view, review
what leaves your device, check optional tools and choose a starting point.
Press `Esc` to skip it. No account or model download is required. **More →
Settings → Replay setup** opens it again without resetting your draft.

Choose **More → Home** to resume work, open a recent workspace or add an
example to the current graph. Adding an example is undoable. Select **Run**
or **Fetch & run** when you want to execute it. In **Settings**, choose
**Home** or **Canvas** for subsequent launches. Both restore your work.

The top bar connects Home, Project tools, Automation and Agent tasks.
Commands, Settings, Activity and Help are on the right. In a narrow window,
hover over an icon to see its name. Press `Esc` to return to your work.

![Home showing the starter graph, recent workspaces and examples](home.png)

Press `Ctrl/Cmd+K` and type part of a command, canvas, node or pinned action
name. Move with the arrow keys and press `Enter` to activate a result. Running
a pinned Ask can send a request. Builds still require separate approval.
Use `Ctrl/Cmd+,` for Settings, `F1` for Help and `Esc` to return to your work.

**Activity** shows up to 48 recent messages from this session. They can
include paths and provider errors. **Settings → Run checks → Copy report**
copies version and status information without those messages or file paths.
These checks look for local tools and files. They do not test credentials,
open the microphone or load speech models.

## Canvas controls

The starter graph lets you edit **Linkboard**, a sample URL shortener, in a
private local draft. The top-left workspace menu opens a trusted project folder.
Toggle the sidebar to switch canvases, find a node or run a pinned action.
**Chat** and **More** sit at the top right. Use **More** for files, model
selection, Dictate, build review and **System**, **Light** or **Dark** appearance.

Use **+** in the toolbar to add a Function, System, Note or a node from the
Library. Select a node to open its floating inspector. Drag nodes to move them,
drag empty canvas to pan in Select mode and scroll to zoom.

Cards show a short description or a relevant function signature or file path.
Check the pins to see saved inputs, missing values, links and results. Hover a
shortened value for more detail. Select the card to inspect or copy the output.

| Action | Shortcut on the canvas |
| --- | --- |
| Hide or restore controls | `F` |
| Open the tool wheel | `Space`, right-click or press and hold on empty canvas |
| Select, draw, erase, capture | `V`, `B`, `E`, `R` |
| Fit the canvas | `0` |
| Zoom in or out | `+` or `=`, `-` |
| Nudge the selection | Arrow keys, with `Shift` for finer steps |
| Delete selected nodes or a wire | `Delete` or `Backspace` |
| Undo or redo | `Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z` or `Ctrl/Cmd+Y` |
| Review a build | `Ctrl/Cmd+B` |
| Cancel an interaction | `Esc` |

Click the canvas before using a letter shortcut if you were editing text.
For a hands-on introduction, press `F1` and choose **Start tutorial**.
The four steps use your open graph. Movement is a real edit you can undo.
Press `Esc` to end the lesson.

## Organize a canvas

Hold `Shift` and click cards to add or remove them. To add several at once,
hold `Shift` and drag from empty canvas. The box selects cards it touches,
in either direction. A plain drag on empty canvas still pans. Click empty
canvas to clear the selection.

Drag any selected card to move the set. Press `Esc` during a drag to put
everything back. Click the selection count to open **Edit selection**.
Use it to align edges or centers, distribute three or more items with equal
gaps, or apply a title prefix to all selected cards. Double-click a selected
card to edit just that one.

![Two selected cards in a frame with the minimap open](editor-frames.png)

| Action | Default shortcut |
| --- | --- |
| Select all cards | `Ctrl/Cmd+A` |
| Copy, paste or duplicate nodes | `Ctrl/Cmd+C`, `Ctrl/Cmd+V`, `Ctrl/Cmd+D` |
| Group into a frame or ungroup | `Ctrl/Cmd+G`, `Ctrl/Cmd+Shift+G` |
| Collapse or expand the primary selection’s frame | `H` |
| Toggle grid snapping or alignment guides | `G`, `Shift+G` |
| Auto-layout | `L` |
| Show or hide the minimap | `M` |
| Save the current view | `P` |
| Next or previous bookmark | `J`, `Shift+J` |

**Copy and paste** works across canvases during the current Aero session.
The private clipboard keeps node definitions, saved inputs, images, frame
membership and wires between copied nodes, including named pins. Paste and
Duplicate assign fresh IDs. They leave out connections to unselected nodes,
ink and build instructions. One undo reverses a paste, duplicate or deletion.

**Frames** are flat. Drag a frame header to move all its cards. Click its
chevron to fold or reopen it. A folded frame still runs and still contributes
to builds. Region captures omit folded cards and their attached wires.
Expand a frame to edit its individual cards or ports.

**Layout** uses the selected nodes when two or more are selected. Otherwise
auto-layout arranges the canvas. Wires determine the order of the columns.
A fully selected frame moves as one item. Undo restores the prior positions.
Grid snapping follows a 26-unit grid. Guides take priority on an axis when
matching edges or centers come within five screen pixels. Both start off.

**Navigation** works at any zoom. Click the minimap to center the canvas.
Each graph can save up to 32 bookmarks with a center and zoom. Visit a view
and use **Remove bookmark** in Commands to delete it. Bookmarks and frames
are optional fields in saved graphs. Older graphs open directly. Use this
version of Aero or newer to reopen graphs containing those fields.

**Change shortcuts** in **Settings → Edit shortcuts** or from Help.
Click a binding or **Set key**, then press a letter or number, optionally
with Shift or Ctrl/Cmd. Conflicts and reserved shortcuts are rejected.
`Esc` cancels recording. **Restore defaults** clears all overrides on this
device. Commands and Help show the current bindings. Drawing tools, undo,
zoom steps and app-level shortcuts have fixed keys.

## Run a canvas

### Daily reading plan

1. Choose **+ → Library → Daily reading plan**. This places two sources and
   a planner, already connected. One undo removes the group.
2. Select **Fetch & run** to read the public feeds and execute the LuaJIT
   functions. No workspace, agent or account is required.
3. Click a headline to open the article or its comment count to open the
   discussion. Each paper has a link, a time slot and a question to guide
   your reading. **Copy plan** copies the itinerary with links. **View plan**
   reopens it after you close it.
4. To change the hour, select the planner, edit **minutes** and run again.
   Only the papers use this time. The news supplies the topics.

The Hacker News node ranks tech stories posted since midnight UTC by points.
Aero checks up to 250 [Hacker News search results](https://hn.algolia.com/api)
using a domain and keyword filter. The node picks up to five stories from the
leading 25 matches. Early in the day there may be fewer.

The arXiv node reads up to 64 new or cross-listed papers from the latest
[computer science announcement](https://info.arxiv.org/help/rss.html).
The report shows the edition date separately, including when the most recent
release predates today. The planner ranks papers by distinct terms shared with
the headlines. A title match earns three points and an abstract-only match
earns one. Ties and days without headlines use announcement order. The first
five papers receive the available time, with longer slots for higher ranks.

### Offline example

Choose **+ → Library → Clamp value → Add to canvas**, then **Run canvas**.
The example clamps 15 to the range 1–10. Its outputs show `result = 10` and
`changed = true`. Select the card and enter `7` for `value`. Run again to see
`result = 7` and `changed = false`. No account, model or project folder is needed.

- Enter numbers, booleans, JSON arrays or objects, or plain text under
  **Inputs**. Use `"42"` for the string 42 or `""` for empty text. A blank
  field is a missing input. JSON `null` is unsupported.
- Drag a right-hand output to a left-hand input or click each in turn.
  Each named input accepts one wire. An output can feed multiple inputs.
  A wire overrides the saved input until you disconnect it.
- **Run canvas** executes LuaJIT nodes in dependency order. A failed node
  blocks nodes that need its result. Independent branches can still finish.
  Select a node to copy a full output value. Use **Stop** to cancel a run.

The graph saves input text, including overrides. Avoid entering secrets.
Results stay in memory and clear when you change an input, definition or wire.
Opening a graph and generating code do not execute functions. Review code
before running it. See [execution limits](security.md#local-execution).

### Debug and test a workflow

Select an executable node, scroll below **Outputs** and open **Debug & test**.

- **Run branch** executes the prerequisites and the selected node. It skips
  downstream nodes and unrelated branches. **Run node** executes only that
  node. For wired inputs it needs upstream results from the last run.
- **Break here** pauses a canvas or branch before the selected node.
  **Step canvas** starts at the first executable node in dependency order.
  **Step** advances one node. **Continue** runs to the next breakpoint or
  the end. **End run** discards the paused run. A feed node still fetches
  its public feed when reached. Paused time does not count toward the limit.
- Select a completed node to inspect resolved inputs, outputs and timings.
  Click a copy icon for full JSON. After 4 MiB of retained inputs, later
  inputs may be unavailable for inspection or capture. A failed node shows
  its error in the inspector.
- Click **History off** to keep the last five runs, again for twenty and
  again to disable and erase history. **Clear** erases entries while keeping
  the current limit. Click an earlier run to cycle through comparisons
  against the latest. History stores statuses, timings and fingerprints
  for detecting output changes. It omits values and error text.

Choose **Capture** after a successful run to keep the selected node’s inputs
and expected outputs. Change the code and choose **Test offline** to check
the new definition against those values in an isolated worker. A fixture
test never fetches feeds or changes canvas inputs. **Copy JSON** puts the
actual data on the system clipboard. Save it privately or edit it and use
**Paste JSON** to replace the fixture. For example, a node with input `x`
and output `result` can use `{"inputs":{"x":2},"expected":{"result":4}}`.
Pasting never starts a test. Use **Forget fixture** to discard it.

Each open canvas keeps one fixture, its breakpoints and optional run history
in memory. Switching canvases or quitting clears them. Keep secrets out of
fixtures, variables and saved inputs.

![An offline fixture passes with two inputs of 10 and an expected total of 20](debug-fixture.png)

### Make a reusable node

A **Plan** card describes a Function for a build. System and Note cards
also describe plans. The inspector identifies these as **Planning**.
Only **Executable · LuaJIT** cards supply values in a local run.

Choose **Library → New node**, or select a planning Function and choose
**Create reusable node**. Describe a Celsius converter, give it one input
named `celsius` and two outputs named `fahrenheit, freezing`. Enter this source
or choose **Generate code** to ask your selected model for a draft.

```lua
return function(input)
  return {
    fahrenheit = input.celsius * 9 / 5 + 32,
    freezing = input.celsius <= 0
  }
end
```

Each side accepts up to six distinct pin names of up to 24 ASCII letters,
digits or underscores. Start names with a letter or underscore. Source must
return a function that accepts an input table and returns named outputs.

**Generate code** sends the name, description and pin names to the selected
model. It leaves existing source, saved inputs and test values out of that
request. **Review Lua and pins** shows the proposed code, previous code
when it differs and any pin changes. For handwritten code, open **Review & test**.

1. Enter disposable JSON such as `{"celsius":0}` in **Test inputs**.
   Choose **Test locally** to run just this draft in the isolated LuaJIT worker.
   Check for `fahrenheit` of `32` and `freezing` of `true`. The worker uses
   those samples only and never requests a live feed. Test data stays in the review.
2. Choose **Discard** to keep your original draft or **Use proposal** to put
   the proposed Lua and pins in the form. For handwritten drafts, choose
   **Back**. Generating, reviewing and accepting never run the draft automatically.
3. Choose **Save to library** to keep a template. Reopen it and choose
   **Add to canvas** to place an editable copy. **Edit code and pins** and
   **Apply to node** update a placed copy in one undo step. Disconnect
   affected wires first. Removing an input drops its saved value on apply.

Editing or deleting a library definition leaves previously placed copies intact.

![Reviewing the result of an isolated addition test before using the proposed Lua and pins](proposal-test.png)

## Reusable functions

A function saves a group of nodes and their internal wires in the local
library. Open **+ → Library → Functions** on any canvas. Use the **Nodes**
tab for individual LuaJIT templates and examples.

- **From selection** appears when a node is selected. Select the last step
  of a process to include that step and everything feeding it. For example,
  select the daily reading planner to include both of its feed nodes.
  If you select multiple cards, the draft contains exactly those cards and
  their internal wires.
- **From canvas** copies all nodes and wires. Delete any extra nodes in
  the draft. Drawing strokes and canvas build instructions stay on the
  original canvas.
- **New function** opens a blank draft. Choose **Open library** to start
  with a saved node or an example. Use **+** to add steps, connect their
  pins and edit their inputs in the inspector. The draft has its own undo
  history. Changes here leave the current canvas untouched.

Open **Details & test** to set a folder, comma-separated tags and a
favorite. Favorites appear first. Search by name, description, folder or
tag in **Functions**. Before saving, check **Exposed pins** for the free
inputs and outputs of each step. Wiring two pins removes them from this
list. The cards and pins remain accessible when you place the function.

Use **Editor** to enter disposable input values in the inspector. Return
to **Details & test** and choose **Test draft** to run executable cards
in the local LuaJIT sandbox. Tests use draft inputs and never fetch live
feeds or read workspace variables. Results stay in the draft. Changing
the graph clears them.

Give the function a name and choose **Save function**. Each subsequent
save advances its revision. Open and save an older library item once to
enable links. Choose how to use it in any workspace.

- **Add to canvas** creates an independent editable copy, including nested
  steps. It keeps the layout, Lua, named pins, input values and images.
- **Link** places a pinned snapshot. It works offline even if the library
  entry is later removed. Saving a new revision never changes a canvas.
- In another draft, choose **Details & test → Link in draft** to add a
  dependency. Functions can nest up to 16 levels and cannot include
  themselves. Update a dependency in its parent draft and save that parent
  before updating the parent's instances.

Select a linked card and open **Library → Functions** or, inside a draft,
**Details & test**. **Review update** shows what will change, including
local edits that would be replaced. Check the Lua, pins and wires. Choose
**Cancel** to keep the old version or **Apply update** to replace that
instance. Matching cards keep their positions and existing input values.
Aero blocks changes that would break an outside wire. Choose **Detach**
to keep the entire instance as an independent copy. Placement, updates
and detaching each take one undo step.

![A three-node reading workflow open in its own function draft](function-draft.png)

### Share a function

Open a saved function, choose **Export…**, review the warning, then choose
**Choose file…**. The JSON includes code, literal input values, images,
organization labels and pinned dependencies. Remove private data before
sharing. You can export a draft without changing the library.

Choose **Import…** in the Functions tab to review a file. Inspect the nodes
and Lua source before saving or running it. Use a new name if the library
already has that name. **Save function** adds the imported copy to the
library with a new identity. Importing, saving and placing a function never
execute it. Use **Test draft** or a canvas run control when ready.

## Defaults, model routes and provider boundaries

Aero checks for configured Pi models on first launch. If it finds any,
it selects **Pi default** for text. Otherwise, choose a source under **More**,
refresh the list, select a model and press **Apply**. Discovery lists models
without sending a chat message. You can also enter a model ID manually.
See [agent setup](../SETUP.md#coding-agents) for installation and sign-in.

- **Codex** uses the official CLI with a ChatGPT subscription login. Choose
  the default or a specific model. Global Codex instructions can prevent
  tool-free proposals while ordinary Ask and Build remain available.
- **Configured Pi models** uses providers already set up in Pi.
  **Local via Pi** connects to an OpenAI-compatible endpoint. Use a trusted
  loopback server if prompts and attachments need to stay on this machine.
- **OpenCode** requires CLI 2.5.0. Providers defined only in project or global
  configuration may be unavailable for isolated proposals.
- **Claude Code** uses your CLI login and either its default model or a model
  you select. Ask can read and search files. Build also allows edits and
  shell commands with your user privileges. Proposals run without tools in
  a temporary directory. See [agent permissions](security.md#agent-permissions).

Choose a **specific vision-capable model** before sending attached images,
canvas drawings or captured regions. **Pi default** cannot verify image support.
A hosted provider receives the request under its own retention policy.

### Choose models by role

Open **Settings → Model routing** or search for **Model routing** with
`Ctrl/Cmd+K`. Choose a model in the picker, then use **Pin current model** on a
role. An unpinned role follows future picker changes. Pins apply across
workspaces and survive a restart. Change or remove them here.

| Role | Where Aero uses it |
| --- | --- |
| Chat | Ask messages and read-only pinned actions |
| Build | Authorized chat, graph and pinned action builds |
| Proposals | Graph proposals from dictation and capture |
| Generation | Lua and pin suggestions in the node library |

![Model routing with individual pins and local inference controls](model-routing.png)

**Discover** checks OpenAI-compatible servers on loopback ports 11434,
1234, 8080 and 8000, plus the configured loopback endpoint if it has a
root or `/v1` path. **Test** sends only “Reply with OK.” to one model and
reports whether text came back and how long it took. Both checks bypass
proxies, refuse redirects and omit credentials. These checks do not run Pi
or establish tool or vision support. Pin a discovered model using the
buttons under it. Actual local agent requests still need Pi. For a server
that requires credentials, configure the endpoint and key variable name
in the picker, then pin it.

## Review a build

1. Choose a trusted workspace and model. In Linkboard, select **Slug generation**
   and describe how the short links should look. Follow its outgoing wire to
   **Link registry** to see what depends on it.
2. Add **Function** cards for required work, **System** cards for standing
   instructions and **Note** cards for context or checks. Wires set prerequisite
   order. An unwired Note still appears in a whole-canvas brief.
3. Give every card a single-line title and a description. Include at least one
   Function. Use **More → Review build** to inspect the workspace, model,
   instructions, attachments and compiled prompt.
4. **Cancel** keeps you on the canvas without sending the brief. **Authorize
   & build** starts one run in a dedicated chat. The agent can edit files
   and run commands with the [permissions of its harness](security.md#agent-permissions).

Graph prompts include relevant function source and wiring. Aero omits
local input fields and runtime results. A whole-canvas build includes the drawing
as the last attachment when ink is present.

### Chat and workspace memory

Use **Ask** for read-only questions. **Build** requests a fresh authorization
for each message, graph build or pinned Build action. **Stop** keeps partial
output and cannot undo edits or commands already completed.

A regular message includes workspace memory and recent messages from the
current conversation. Graph builds and pinned actions start dedicated chats
with workspace memory and no prior conversation. Review **Edit memory** before
putting sensitive information in a shared prompt.

In Ask mode, type a message and choose **Context** to inspect the exact
prompt Aero has assembled. **Send Ask** submits it and **Cancel** preserves
the draft. The regular **Send** button still sends an Ask directly.
**Review build** always shows the prompt before **Authorize & send**.
In either chat review, use `Page Up` and `Page Down` to scroll, or `Home`
and `End` to jump to the start and end of the request.
If you change the destination, conversation or context, review again.
History is limited to 12 entries, 2,000 characters each and 6,000 in total.
The provider may add its own instructions or read workspace files using
the permitted tools.

### Supervise an agent

Choose **Tasks** in an active chat or search for **Agent tasks**. The live
panel shows the model, elapsed time, latest activity and up to six recent
tool events. Use **Chat** to read the full stream or **Stop** to cancel.
A command may produce both start and completion events.

![Agent tasks during a supervised build with a simulated Pi tool event](agent-tasks.png)

The session log holds the latest 32 requests across workspaces, including
tool-free proposals. Provider reports can include input, output, cache read,
cache write and reasoning tokens and a USD cost. These categories can
overlap. Missing counters are left out and Aero never estimates prices.
Use the provider’s account statement for billing.

**Diagnostics → Agent log → Copy safe log** copies only the Aero version,
provider type, task type, outcome, elapsed milliseconds and tool event
count. It excludes prompts, model IDs, responses, paths, tool arguments,
error details and usage. **Clear finished** removes completed summaries.
This does not erase chat history, Activity messages or checkpoints.

### Git and checkpoints

Open **Agent tasks → Git and checkpoints** or search for **checkpoints**.
Use **Status**, **Branches**, **Commits**, **Unstaged** and **Staged**
to inspect the local repository. **Refresh** reads it again. Aero shows
up to 30 commits affecting the open folder and does not fetch, switch
branches or change the index.

Each authorized build takes a file checkpoint before the provider starts.
**Builds** compares eligible files before and after the run, including
changes from other programs. Checkpoints also work in ordinary folders.
For example, if you edited a file before the build, restoring it brings
back your edited text, even if that text was never committed.

1. Choose a build by time, then **Review** beside a file. Read both sides
   of the change. A preview may be shortened or unavailable for binary data.
2. Choose **Restore file** or **Remove file** for a newly created file.
   This affects the whole file, including any concurrent edits shown.
3. Confirm the individual operation. Aero refuses a stale file, a changed
   branch, commit or index, or a missing parent directory. It leaves other
   files alone. Use Git or your own backup if a restore is unavailable.

Only the last three builds across workspaces are kept, in memory until
exit. [Checkpoint limits and exclusions](security.md#checkpoint-scope)
apply. Stopping a build cannot reverse external actions.

### Releases and updates

Open **Settings → Aero updates** for notes on this build. **Check for
updates** contacts GitHub only when requested. On an eligible Linux
desktop installation, verify the download and separately choose
**Install on quit**. You can cancel before quitting. Other installations
use their original update method. See [release verification and
installation requirements](releases.md).

### Named canvases and pinned actions

Use **+** beside **Canvases** in the sidebar to add a canvas. The active
canvas menu lets you rename, duplicate or delete it. A duplicate includes
images and ink. Deleting a canvas also removes pins that target it.

Use **+** beside **Pinned actions** to save a named Ask or Build action.
Choose **Whole canvas** for the entire plan or **One Function** for the target
and its upstream prerequisites. The latter excludes downstream nodes, unrelated
images, the canvas drawing and the global build instruction. Run the action
from any canvas in the same workspace. It reads the latest source graph.

Add `Use {{base_url}} as the sample host.` to **Slug generation**, then pin
**Link registry**. Each run asks for `base_url`. The app inserts the value
literally once and stores the placeholder in the history. The model can still
quote the supplied value in its reply.

## Sketch and capture

Press `B` to draw. Cycle the color swatch, choose one of three widths or use
the arrow to move the shelf to the other side. Floating tools hide during a
stroke. Press `F` to keep controls hidden and `0` to fit the drawing.
A pressure-sensitive pen varies the line width. A mouse or trackpad keeps
the selected width. Press `E` and choose **Whole stroke** to remove an entire
stroke or **Cut segment** to trim the area under the eraser. Each gesture is
one undo step. Press `V` to return to selection.

1. Press `R` and drag a rectangle without drawing ink, or draw a closed,
   nearly axis-aligned box with the pen. The highlighted area is ready to
   capture. Press `Esc` to cancel. A hand-drawn box stays as ink.
2. **Double-tapping inside the selection sends the crop immediately** to your
   chosen vision model. Hovering and a single tap send nothing. The crop is
   a PNG rendered from the selected graph area. Other windows stay private.
3. Review the proposed nodes and wires. **Append** adds them to your graph in
   one undoable edit. You can also retry, send a follow-up about the crop or
   dismiss the preview. Appending a proposal never starts a build.

## Dictate a workflow

Open **More → Dictate**. Type or paste a transcript, import a compatible WAV,
or choose a model under **Local speech**. If prompted, press **Download model**
and wait for **Ready**. See [offline speech setup](../SETUP.md#offline-local-speech)
for model sizes, microphone permissions and audio formats.

Choose **Parakeet · Live English** and press **Start mic** to see words as
you speak. The preview can change. **Stop & transcribe** puts the final
text in the editor. If you type during the recording, Aero appends the
result after your edits. Press **Esc** during recording to discard the take.
Recording stops automatically after three minutes. Choose **Whisper ·
Multilingual** for other languages. Both Whisper options transcribe after
recording ends.

You can use the editor without configuring an agent. If you want a workflow,
**Choose graph model** returns you to your draft without sending it.
Review the text before choosing **Generate graph**. Only the transcript goes
to the selected model. Editing it invalidates an earlier preview. **Append**
preserves the current graph. **Replace** discards it and keeps only the
proposed nodes and wires. Check the choice before pressing **Apply**.
You can undo the change.

### Use voice tools

In **Dictate**, hold **F8** to talk and release to transcribe. Open **Voice
tools** and check the transcript. Use **Add to chat draft** to append it to
the open workspace conversation. You still need to press Send. Select a
card before opening Dictate to append text to its description in one
undoable edit. These actions leave Lua source and pin values alone.

For navigation, say or type `open chat`, `open canvas`, `fit canvas`,
`next node`, `previous node` or `show` followed by a unique card title.
Check the destination and press its button to go there. Speech cannot
approve a job, send a prompt or start a build.

- Leave the input blank for the default microphone. On Linux, enter
  `pipewire:12`, `pulse:desk.mic` or `alsa:hw:2,0` with your own device
  identifier. On macOS and Windows, enter the exact device name.
- Noise suppression filters low frequencies and attenuates quiet background
  sound. Silence detection stops a take after two quiet seconds following
  audible input. Leave both off to record without those adjustments.
- Vocabulary accepts up to 64 lines such as `arrow = Aero`. The longest
  whole phrase wins. These corrections apply locally after recognition.
  Choose **Save voice options** to keep these settings on this device.
- **Read aloud** sends up to 4,096 bytes of reviewed text to local speech
  synthesis. Linux needs `espeak-ng` or `espeak`. macOS uses `say` and
  Windows uses System.Speech. **Stop playback** interrupts it.
- **Remove download… → Confirm removal** checks the selected model before
  deleting Aero’s downloaded copy. Packaged and custom models stay in place.

## Automation

Open a workspace and choose **Automation** from `Ctrl/Cmd+K` or Settings.
Each canvas has one local JSON recipe. Try the starter recipe with
**Review access → Approve & run**. It parses two CSV rows and selects the
first name, `Reading`. **Back to draft** cancels the review. **Save recipe**
validates and stores the draft without granting access. **Examples** replaces
the draft in the editor. Save your work before switching canvases or quitting.

![Aero’s Automation editor with the offline CSV recipe](automation.png)

### Pass data through a workflow

Each step receives the previous result, starting with the optional `input`.
For a local file example, make an **Aero Data** folder in the workspace.
Put a file named `sessions.csv` there with the header `name,minutes` and a
second line `Reading,15`. Review and run this recipe once.

```json
{
  "steps": [
    {"call": {"op": "read_file", "path": "sessions.csv"}},
    {"call": {"op": "parse_csv"}},
    {"pick": "/0/name"},
    {"call": {"op": "create_file", "path": "first.txt"}}
  ]
}
```

Open `first.txt` to see the name. A second run refuses to replace the file.
Use `pick` with a JSON pointer to extract a field. The empty pointer selects
the entire value. A missing selection stops the job.

To run LuaJIT in the middle, put `${automation}` in an unwired input on the
canvas. Choose **Examples → Run a canvas branch** and select an output.
Use the resulting `canvas` step in your recipe. It contains the node ID and
output name. The reviewed graph and its prerequisites run offline with
their saved inputs and the previous result as the only variable. Profile
values and automatic public feed requests are disabled here. Later edits
do not change an already armed job.

### Choose an operation

Put the operation and its fixed settings inside a `call` step. Files must be
under **Aero Data**, including any existing subfolders. Use ordinary ASCII
names with letters, numbers, spaces, dots, underscores and hyphens. Hidden
names, links, devices and parent paths are rejected.

| Operation | Settings and result |
| --- | --- |
| `read_file`, `create_file` | `path` names a UTF-8 file. Create writes text or encodes a JSON value in a new .txt, .md, .json, .csv, .xml or .ics file. |
| `parse_json`, `format_json` | Convert text to a JSON value or a value to compact JSON text. |
| `parse_csv`, `format_csv` | Convert CSV with a header to records or matching records to CSV. Use up to 512 rows and 64 columns. Formatting rejects formula-like cells. |
| `sqlite_rows` | `path` names a standalone SQLite snapshot up to 8 MiB. Read up to 100 rows from one ordinary `table`. No arbitrary SQL or blobs. |
| `http_get`, `http_post` | `url` is a fixed public HTTPS endpoint. POST sends the current value as JSON. Successful requests return `status` and text `body`. With a bearer credential only the status is returned. |
| `rss` | `url` points to RSS or Atom. Returns up to 50 entries with title, link and date. |
| `github_issues` | Set `owner` and `repo`. Returns issue numbers and titles among the first 20 open results, excluding pull requests. |
| `mail_draft` | Set one `to` address. Pass text or an object with `body` and optional `subject`. Aero asks the default mail app to open a draft. Review it there before sending. |
| `calendar_event` | Set a new .ics `path`. Pass `summary`, RFC 3339 `start` and `end`, and optional `description`. Import the file into your calendar separately. |
| `open_browser` | Ask the default browser to open the approved HTTPS `url`. Its own account and redirect settings apply. |

Use a plain HTTPS domain and path without a port, query, fragment, escapes or
embedded credentials. Programmatic requests reject private addresses and
redirects. To use a bearer token, add a reference such as
`"credential": "issues"` to an HTTP or GitHub operation. Supply its value in
the masked field during review. Check every destination using the name.
Tokens expire with the approval. Never put tokens in the recipe, graph,
profile, URLs or files processed by a job.

### Conditions, repetition and retries

Each of these objects can go in `steps`. **Review access** lists both sides
of a condition even when only one will run.

```json
{
  "input": {"ready": true},
  "steps": [
    {"branch": {
      "pointer": "/ready", "equals": true,
      "then": [{"repeat": {"times": 2, "steps": [{"delay_ms": 250}]}}],
      "otherwise": [{"delay_ms": 1000}]
    }},
    {"retry": {
      "attempts": 3, "wait_ms": 500,
      "steps": [{"call": {"op": "read_file", "path": "sessions.csv"}}]
    }}
  ]
}
```

A condition compares JSON values exactly. A missing field follows
`otherwise`, which can be omitted. Repeat passes each result to the next
iteration. A retry starts from the original block input and permits only
read-only steps. Use 1–16 repetitions, 2–4 attempts, up to 5 seconds between
attempts and up to 30 seconds per delay. A job allows 64 expanded steps,
six levels of nesting, 64 KiB per value and 60 seconds total.

### Triggers and background jobs

Omit `trigger` to run once. Otherwise set one of the following objects as
the top-level `trigger` and choose **Review access → Approve & arm**.

| Trigger | What starts the job |
| --- | --- |
| `{"kind":"schedule","seconds":3600}` | Each interval after arming, from 10 seconds to 7 days. |
| `{"kind":"file","path":"sessions.csv"}` | Creation, a metadata change or removal of this file under **Aero Data**. |
| `{"kind":"shortcut"}` | **F9** in the active Aero canvas, chat or Automation page. |
| `{"kind":"webhook","port":8025,"credential":"local-hook"}` | An empty HTTP/1.1 POST to `http://127.0.0.1:8025/aero`. Use that exact host and port and an Authorization bearer header with a dedicated 16–256 character token. Request contents never enter the recipe. |

Jobs run one at a time while Aero is open. Close the page or minimize the
window to keep working. Signals can coalesce or be dropped while busy,
paused or within two seconds of completion. Use **Pause triggers** to
suspend new starts. **Stop & revoke** cancels the job and releases access.
The tray offers the same controls on supported desktops. Set `"notify": true`
for generic desktop success and error notifications. Desktop services may
be unavailable. Reopen Automation to inspect the latest result or error.

An approval ends at the first failed job, after 100 runs or 30 days, or
when you stop, switch canvases or quit. Restarting leaves triggers off.
If a job was interrupted, inspect the destination before reviewing again.
Actions already taken cannot be undone by stopping. The recipe and status
are private to this device. Results remain in memory unless you copy them
or a step writes or sends them. See [automation security](security.md#automation).

## Project tools

Choose **Home → Project tools** or press `Ctrl/Cmd+K` and type **Project
tools**. Open a trusted workspace to save profiles, snapshots and backups.
You can still search or manage images from a local draft.

### Run with a profile

In **Profiles**, enter a new profile name and add one variable per line.
For example, save `maximum=10` in a profile called **Demo**. Choose
**Save and activate**. In the Clamp example, enter `${maximum}` in the
**maximum** input and run the canvas. The saved graph keeps the placeholder.
A wire overrides it. Values follow the same number, text and JSON rules as
ordinary inputs. A missing variable produces an error on the affected node.

Use a second name to save a copy with different values. Click a profile
to activate it. Save edits first, as switching replaces the fields. Each
workspace can have up to 32 profiles with 128 variables each. **Delete
active** requires confirmation and leaves at least one profile.
Use ordinary data only. The values are plain text, visible to local Lua and
inspectable in a run. They are not a credential store.

### Save and recover a canvas

1. In **Recovery**, choose **Save snapshot**. This preserves the current
   canvas and its images, ink, saved input values and links. Keep up to
   32 manual snapshots per workspace.
2. Optionally enable **rolling saves**. Each changed graph save keeps a
   recovery copy, up to 10 across the workspace and 256 MiB in total.
   Turning it off keeps existing copies. Delete a revision with **Delete**
   and **Confirm delete**.
3. Choose **Review** next to a recovery point, then **Add copies**.
   The recovered canvas opens under a new name. The original stays intact.
   If the original workspace will not open, open a different folder and
   recover into it. Use **Include folder** for a workspace outside Recents.

### Move a project or sync through a folder

**Transfer → Export backup** writes one JSON file with all canvases in the
workspace, including Lua, saved inputs, images and ink. The limit is 256 MiB.
Private profiles, chats, workspace memory, pinned actions, run history and the
global library stay on this device. Linked snapshots travel with the graph
and still run offline. Use [function export](#share-a-function) separately
to share an editable library definition.

Open a destination workspace and choose **Review backup**. Check the canvas
list and counts, then choose **Add copies** or **Cancel**. Duplicate names
get a numeric suffix. Review imported code before running it.

For optional manual sync choose a folder you already share between devices.
**Publish copy** writes a new backup each time. **Receive** opens that folder
to choose a backup for review. Aero never merges or publishes in the background.
**Disconnect** forgets the folder and leaves the files there. Anyone who can
read a backup can see its contents.

### Find saved work and manage images

**Search** checks recent workspace and canvas names, node titles and
descriptions, chat names and messages, and function names, descriptions,
folders and tags. Use **Include folder** to include one older workspace
while Project tools stays open. Type a phrase and press Enter. Results
show up to 100 matches and skip unreadable files. A result in another
workspace opens that workspace at its last canvas. A function result
opens the library.

**Images** lists the current canvas’s attachments by node, size and
dimensions. **Show node** takes you to the card. **Detach** removes only
that reference. Undo on the canvas to restore it. Older snapshots and
exported files keep their copies.

## Autosave and recovery

Aero saves edits in the [private data directory](../SETUP.md#data-directory).
Before you choose a workspace, changes go to `draft-graph.json`. Switching
canvases, changing workspaces and closing the window flush pending edits.

If another window has changed or deleted the file, a conflict keeps your
edits in memory. Use **More → Save As** to rescue a copy outside the app’s
data directory before closing. If a durability warning appears, retry the
save. The replacement reached disk but the directory sync failed.

See [data handling and limits](security.md) for storage budgets, private
files and the information sent to each harness.
