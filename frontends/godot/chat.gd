extends Node
## Ask by default. Only a reviewed, explicitly approved request can write.

var app
var bridge := LooseleafAsk.new()
var panel := PanelContainer.new()
var folder := FileDialog.new()
var workspace := ""
var choose := Button.new()
var provider := OptionButton.new()
var model := LineEdit.new()
var transcript := RichTextLabel.new()
var status := Label.new()
var draft := TextEdit.new()
var include_canvas := CheckBox.new()
var send := Button.new()
var reset := Button.new()
var dismiss := Button.new()
var title := Label.new()
var hint := Label.new()
var busy := false
var question := ""
var response := ""
var failure := ""
var history: Array[String] = []
var scope := []
var accent: Color
var muted: Color
var models := Button.new()
var build := Button.new()
var git := Button.new()
var activity := Button.new()
var review := AcceptDialog.new()
var view := OptionButton.new()
var files := OptionButton.new()
var details := RichTextLabel.new()
var consent := CheckBox.new()
var approve := Button.new()
var job := ""
var mode := ""
var report := {}
var restore_target := []
var building := false
const PAGE_SIZE := 12000

func setup(host) -> void:
	app = host
	set_process(false)
	var layer := CanvasLayer.new()
	layer.layer = 4
	add_child(layer)
	layer.add_child(panel)
	panel.hide()
	panel.set_anchors_and_offsets_preset(Control.PRESET_RIGHT_WIDE)
	panel.offset_left = -410
	panel.offset_right = -16
	panel.offset_top = 78
	panel.offset_bottom = -54
	panel.mouse_filter = Control.MOUSE_FILTER_STOP
	panel.mouse_force_pass_scroll_events = false
	panel.theme = Theme.new()
	panel.theme.default_font_size = 14
	var stack := VBoxContainer.new()
	stack.add_theme_constant_override("separation", 9)
	panel.add_child(stack)
	var header := HBoxContainer.new()
	stack.add_child(header)
	title.add_theme_font_size_override("font_size", 16)
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	header.add_child(title)
	reset.text = "New chat"
	reset.pressed.connect(_clear)
	header.add_child(reset)
	dismiss.text = "×"
	dismiss.tooltip_text = "Close and stop reply  ·  Esc"
	dismiss.custom_minimum_size.x = 30
	dismiss.pressed.connect(close)
	header.add_child(dismiss)

	choose.text = "Choose trusted workspace…"
	choose.alignment = HORIZONTAL_ALIGNMENT_LEFT
	choose.clip_text = true
	choose.icon = app.icon("box")
	choose.add_theme_constant_override("icon_max_width", 16)
	stack.add_child(choose)
	folder.access = FileDialog.ACCESS_FILESYSTEM
	folder.file_mode = FileDialog.FILE_MODE_OPEN_DIR
	folder.title = "Choose a trusted workspace the agent may read"
	folder.ok_button_text = "Trust folder"
	add_child(folder)
	choose.pressed.connect(func(): folder.popup_centered_ratio(0.7))
	folder.dir_selected.connect(_select_folder)
	var settings := HBoxContainer.new()
	stack.add_child(settings)
	for name in ["Codex", "Claude Code", "Pi", "OpenCode"]:
		provider.add_item(name)
	provider.item_selected.connect(_provider_changed)
	settings.add_child(provider)
	model.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	model.placeholder_text = "Model ID"
	model.tooltip_text = "Use a model ID supported by your installed CLI"
	settings.add_child(model)
	models.text = "Models…"
	models.tooltip_text = "Discover models using the selected provider. This may contact its service."
	models.pressed.connect(_discover)
	settings.add_child(models)
	var tools := HBoxContainer.new()
	stack.add_child(tools)
	for button in [git, activity, build]:
		button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		tools.add_child(button)
	git.text = "Git review"
	git.pressed.connect(_git)
	activity.text = "Activity"
	activity.pressed.connect(_activity)
	build.text = "Preview Build"
	build.tooltip_text = "Review this draft before authorizing any commands or file changes"
	build.pressed.connect(_submit.bind(true))
	_setup_review()
	hint.text = "Your provider can read files in the trusted folder."
	hint.add_theme_font_size_override("font_size", 12)
	hint.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	stack.add_child(hint)

	transcript.size_flags_vertical = Control.SIZE_EXPAND_FILL
	transcript.selection_enabled = true
	transcript.scroll_following = true
	transcript.context_menu_enabled = true
	transcript.add_theme_font_size_override("normal_font_size", 14)
	stack.add_child(transcript)
	status.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	status.add_theme_font_size_override("font_size", 12)
	stack.add_child(status)
	draft.custom_minimum_size.y = 82
	draft.placeholder_text = "Ask about this workspace…"
	draft.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	draft.gui_input.connect(_composer_key)
	stack.add_child(draft)
	var actions := HBoxContainer.new()
	stack.add_child(actions)
	include_canvas.text = "Include canvas brief"
	include_canvas.tooltip_text = "Send the compiled canvas text with this question"
	include_canvas.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	actions.add_child(include_canvas)
	send.custom_minimum_size = Vector2(78, 34)
	send.pressed.connect(_submit)
	actions.add_child(send)
	_running(false)
	_clear()

func _box(color: Color, padding := 7) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(8)
	box.set_content_margin_all(padding)
	return box

func _colors() -> void:
	var paper := Color("#222529") if app.dark else Color("#fafaf7")
	var soft := Color("#303439") if app.dark else Color("#eaece8")
	var ink := Color("#f4f3ec") if app.dark else Color("#232925")
	muted = Color("#adb5bb") if app.dark else Color("#58665f")
	accent = Color("#9be4c3") if app.dark else Color("#167054")
	var frame := _box(paper, 14)
	frame.set_corner_radius_all(15)
	frame.set_border_width_all(1)
	frame.border_color = ink.lerp(paper, 0.85)
	frame.shadow_size = 12
	frame.shadow_color = Color(0, 0, 0, 0.18)
	panel.add_theme_stylebox_override("panel", frame)
	title.add_theme_color_override("font_color", ink)
	hint.add_theme_color_override("font_color", muted)
	status.add_theme_color_override("font_color", muted)
	transcript.add_theme_color_override("default_color", ink)
	details.add_theme_color_override("default_color", ink)
	review.add_theme_stylebox_override("panel", frame)
	for control in [choose, provider, model, draft, reset, dismiss, send, include_canvas, models, build, git, activity, view, files, consent, approve, review.get_ok_button()]:
		for key in ["font_color", "font_hover_color", "font_focus_color", "font_pressed_color", "caret_color", "icon_normal_color"]:
			control.add_theme_color_override(key, ink)
		control.add_theme_color_override("font_placeholder_color", muted)
		control.add_theme_color_override("font_disabled_color", muted)
		if not control is CheckBox:
			control.add_theme_stylebox_override("normal", _box(soft))
			control.add_theme_stylebox_override("hover", _box(soft.lerp(accent, 0.13)))
			control.add_theme_stylebox_override("pressed", _box(soft.lerp(accent, 0.2)))
	send.add_theme_stylebox_override("normal", _box(soft.lerp(accent, 0.23)))

func open() -> void:
	_colors()
	panel.show()
	draft.grab_focus()

func close() -> void:
	folder.hide()
	review.hide()
	bridge.cancel_discovery()
	if busy:
		_stop()
	include_canvas.button_pressed = false
	panel.hide()

func is_open() -> bool:
	return panel.visible

func _exit_tree() -> void:
	bridge.shutdown()

func _select_folder(path: String) -> void:
	if busy or job or review.visible:
		return
	var result: Dictionary = JSON.parse_string(bridge.trust_folder(path))
	if result.has("error"):
		app._message(result.error, true)
		return
	path = result.path
	workspace = path
	choose.text = path
	choose.tooltip_text = path
	_clear()

func _provider_changed(index: int) -> void:
	model.clear()
	model.placeholder_text = "provider/model" if index >= 2 else "Model ID"
	_clear()
	model.grab_focus()

func _clear() -> void:
	history.clear()
	scope.clear()
	transcript.clear()
	include_canvas.button_pressed = false
	status.text = "Choose a trusted folder to begin." if workspace.is_empty() else "Ready for a question."

func _composer_key(event: InputEvent) -> void:
	if event is InputEventKey and event.keycode in [KEY_ENTER, KEY_KP_ENTER] and event.is_command_or_control_pressed():
		draft.accept_event()
		if event.pressed and not event.echo and not busy:
			_submit()

func handle_key(event: InputEventKey) -> bool:
	if not is_open():
		return false
	if event.keycode == KEY_ESCAPE:
		close()
		return true
	var focus := get_viewport().gui_get_focus_owner()
	return focus != null and panel.is_ancestor_of(focus)

func _running(active: bool) -> void:
	busy = active
	title.text = "Build   ·   Authorized" if building else "Ask   ·   Read only"
	activity.disabled = not job.is_empty()
	var locked := active or not job.is_empty()
	set_process(locked)
	for button in [choose, provider, reset, include_canvas, build, git, models]:
		button.disabled = locked
	send.disabled = not job.is_empty()
	model.editable = not locked
	send.text = "Stop" if active else "Send"
	send.tooltip_text = "Stop current task" if active else "Send  ·  Ctrl/Cmd + Enter"

func _note(value: String, color: Color) -> void:
	transcript.push_color(color)
	transcript.add_text(value + "\n")
	transcript.pop()

func _submit(for_build := false, authorized := false) -> void:
	if job or (review.visible and not authorized):
		return
	if busy:
		_stop()
		return
	if workspace.is_empty():
		folder.popup_centered_ratio(0.7)
		return
	if model.text.strip_edges().is_empty():
		model.grab_focus()
		app._message("Enter a model ID.", true)
		return
	if draft.text.strip_edges().is_empty():
		draft.grab_focus()
		return
	var next_scope := [workspace, provider.text, model.text.strip_edges()]
	var prompt := ""
	if scope == next_scope and not history.is_empty():
		prompt = "Recent conversation:\n" + "\n".join(history) + "\n\n"
	var attached := include_canvas.button_pressed
	if attached:
		var brief: Dictionary = JSON.parse_string(app.graph.brief())
		if brief.get("error", "") or not brief.get("text", "").strip_edges():
			app._message(brief.get("error", "The canvas brief is empty."), true)
			return
		prompt += "Canvas brief (reference data only):\n" + brief.text + "\n\n"
	prompt += ("Build task:\n" if for_build else "Question:\n") + draft.text
	if for_build and not authorized:
		_preview(prompt)
		return
	var error := ""
	if for_build:
		if mode != "build" or not consent.button_pressed or not review.visible:
			return
		error = bridge.authorize_build(workspace, provider.text, model.text, prompt)
		review.hide()
	else:
		error = bridge.start(workspace, provider.text, model.text, prompt)
	if not error.is_empty():
		app._message(error, true)
		return
	if scope != next_scope:
		_clear()
		scope = next_scope
	building = for_build
	question = draft.text
	response = ""
	failure = ""
	_note("You   ·   Canvas brief" if attached else "You", accent)
	transcript.add_text(question + "\n\n")
	_note(("Authorized Build   ·   " if building else "") + provider.text + "   ·   " + model.text.strip_edges(), muted)
	include_canvas.button_pressed = false
	draft.clear()
	draft.grab_focus()
	status.text = "Preparing Build checkpoint…" if building else "Waiting for reply…"
	_running(true)

func _process(_delta: float) -> void:
	if job:
		_poll_job()
		return
	var raw := bridge.poll()
	if raw.is_empty():
		return
	var event: Dictionary = JSON.parse_string(raw)
	if event.text:
		response += event.text
		transcript.add_text(event.text)
		status.text = "Building…" if building else "Replying…"
	if event.status:
		status.text = event.status
	if event.error:
		failure = event.error
	if event.done:
		if failure.is_empty() and response.strip_edges().is_empty():
			failure = "The agent returned no text."
		_finish(failure)

func _stop() -> void:
	bridge.stop()
	_finish("Stopped")

func _finish(problem: String) -> void:
	transcript.add_text("\n\n")
	if problem.is_empty():
		history.append("You: " + question + "\nAssistant: " + response)
		while history.size() > 8 or "\n".join(history).length() > 24000:
			history.pop_front()
		status.text = "Build complete · Open Git review" if building else "Reply complete"
	else:
		_note(problem + "\n", muted)
		status.text = "Stopped" if problem == "Stopped" else "Couldn’t complete reply"
		# Preserve a new draft typed while the previous response streamed.
		if draft.text.is_empty():
			draft.text = question
			draft.set_caret_line(draft.get_line_count() - 1)
			draft.set_caret_column(draft.get_line(draft.get_caret_line()).length())
	if building and problem:
		status.text += " · Check Git review for changes"
	building = false
	question = ""
	response = ""
	_running(false)

func actions() -> Array:
	return [["Git and checkpoints", _git], ["Agent activity", _activity]]

func _setup_review() -> void:
	add_child(review)
	review.ok_button_text = "Close"
	review.visibility_changed.connect(_review_visibility)
	var body := VBoxContainer.new()
	body.add_theme_constant_override("separation", 10)
	review.add_child(body)
	for picker in [view, files]:
		picker.fit_to_longest_item = false
		picker.clip_text = true
		body.add_child(picker)
	view.item_selected.connect(_view_selected)
	files.item_selected.connect(_file_selected)
	details.custom_minimum_size = Vector2(350, 160)
	details.size_flags_vertical = Control.SIZE_EXPAND_FILL
	details.selection_enabled = true
	details.add_theme_font_size_override("normal_font_size", 15)
	body.add_child(details)
	consent.text = "I approve this action once"
	consent.toggled.connect(func(on): approve.disabled = not on)
	body.add_child(consent)
	approve.pressed.connect(_approve)
	body.add_child(approve)

func _review_visibility() -> void:
	if review.visible:
		return
	bridge.discard_preview()
	mode = ""
	report.clear()
	view.clear()
	files.clear()
	details.clear()
	_disarm()

func _disarm() -> void:
	restore_target.clear()
	consent.button_pressed = false
	consent.hide()
	approve.disabled = true
	approve.hide()

func _show_review(kind: String, caption: String) -> void:
	mode = kind
	review.title = caption
	view.hide()
	files.hide()
	_disarm()
	review.min_size = Vector2i(750, 590).min(Vector2i(get_viewport().get_visible_rect().size * 0.9))
	review.popup_centered(review.min_size)

func _preview(prompt: String) -> void:
	var result: Dictionary = JSON.parse_string(bridge.preview_build(workspace, provider.text, model.text, prompt))
	if result.has("error"):
		app._message(result.error, true)
		return
	_show_review("build", "Authorize one Build")
	var policy := "Commands run with your user privileges, without an OS sandbox. They can affect files outside this folder."
	if result.provider == "Codex":
		policy = "Codex runs commands in its workspace-write sandbox."
	details.text = "%s   ·   %s\n%s\n\n" % [result.provider, result.model, result.folder]
	details.add_text(policy + " The agent can edit and delete files without further approval.\n\n")
	details.add_text("Only eligible files are checkpointed in this session. Large files, links, Git internals and output folders may be excluded. Concurrent edits can appear in review.\n\n")
	details.add_text("Exact prompt\n\n" + result.prompt)
	consent.show()
	approve.text = "Authorize & run Build"
	approve.show()

func _approve() -> void:
	if not consent.button_pressed or not review.visible or busy or job:
		return
	if mode == "build":
		_submit(true, true)
	elif mode == "git" and not restore_target.is_empty():
		var target := restore_target.duplicate()
		review.hide()
		if workspace == target[0]:
			_begin("restore", bridge.restore_file(workspace, target[1], target[2], OS.get_user_data_dir(), OS.get_data_dir()))

func _activity() -> void:
	if not is_open():
		app.chat()
	if not review.visible and not job:
		_show_review("activity", "Agent activity · This session")
		details.text = bridge.agent_status()

func _git() -> void:
	if not is_open():
		app.chat()
	if busy or job or review.visible:
		return
	if workspace.is_empty():
		folder.popup_centered_ratio(0.7)
		return
	_begin("git", bridge.inspect_git(workspace))

func _discover() -> void:
	if not busy and not job:
		_begin("models", bridge.discover_models(provider.text))

func _begin(task: String, error: String) -> void:
	if error:
		app._message(error, true)
		return
	job = task
	status.text = {"git":"Reading Git and checkpoints…", "models":"Discovering models…", "restore":"Checking file and workspace…"}[job]
	_running(false)

func _poll_job() -> void:
	var raw := bridge.poll_job()
	if raw.is_empty():
		return
	var result: Dictionary = JSON.parse_string(raw)
	var task := job
	job = ""
	_running(false)
	if result.has("error"):
		status.text = result.error
		if is_open():
			app._message(result.error, true)
		return
	if task == "restore":
		status.text = "Selected file restored · Index unchanged"
		return
	status.text = "Ready"
	if not is_open() or review.visible:
		return
	if task == "models":
		if result.models.is_empty():
			status.text = "No models found. Enter a model ID."
			return
		_show_review("models", "Choose a model · " + provider.text)
		view.add_item("Select a model…")
		for item in result.models:
			view.add_item(item.label + "   ·   " + item.id)
			view.set_item_metadata(view.item_count - 1, item.id)
		view.show()
		details.text = "Selecting a model fills in the model ID. You can also enter one manually."
		return
	_show_review("git", "Git and checkpoints · " + workspace)
	report = result
	for i in report.views.size():
		view.add_item(["Status", "Branches", "Recent commits", "Unstaged", "Staged"][i])
	for checkpoint in report.builds:
		view.add_item("Build · %s · %d files" % [checkpoint.time, checkpoint.files.size()])
	view.show()
	view.select(0 if report.builds.is_empty() else report.views.size())
	_view_selected(view.selected)

func _view_selected(index: int) -> void:
	if mode == "models":
		if index > 0:
			model.text = view.get_item_metadata(index)
			review.hide()
			draft.grab_focus()
		return
	_disarm()
	files.clear()
	files.hide()
	details.clear()
	if index < report.views.size():
		var pages := ceili(float(report.views[index].length()) / PAGE_SIZE)
		if pages > 1:
			for page in pages:
				files.add_item("Page %d of %d" % [page + 1, pages])
			files.show()
		_git_page(0)
		return
	var checkpoint: Dictionary = report.builds[index - report.views.size()]
	details.add_text("%s\n%d files · %d skipped\nChanges may include concurrent edits. Only the last three session checkpoints are retained.\n%s" % [workspace, checkpoint.files.size(), checkpoint.skipped, checkpoint.warning])
	if not checkpoint.files.is_empty():
		files.add_item("Select a file to review…")
		for path in checkpoint.files:
			files.add_item(path)
		files.show()

func _git_page(index: int) -> void:
	details.clear()
	var text: String = report.views[view.selected].substr(index * PAGE_SIZE, PAGE_SIZE)
	details.add_text(text if text else "No entries.")
	if report.builds.is_empty():
		details.add_text("\n\nNo completed Build checkpoints for this folder this session.")

func _file_selected(index: int) -> void:
	_disarm()
	if view.selected < report.views.size():
		_git_page(index)
		return
	if index == 0:
		_view_selected(view.selected)
		return
	var checkpoint: Dictionary = report.builds[view.selected - report.views.size()]
	var result: Dictionary = JSON.parse_string(bridge.file_preview(workspace, checkpoint.id, index - 1))
	details.clear()
	if result.has("error"):
		details.add_text(result.error)
		return
	details.add_text("%s   ·   %s\n" % [workspace, checkpoint.time])
	if result.allowed:
		restore_target = [workspace, checkpoint.id, index - 1]
		approve.text = result.action
		consent.show()
		approve.show()
		details.add_text("This will undo all changes recorded for this path, including concurrent edits. The Git index stays unchanged.\n\n")
	else:
		details.add_text(checkpoint.warning + " Restore unavailable for this file.\n\n")
	details.add_text(result.text)
