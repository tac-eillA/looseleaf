extends Node
## Session-only Ask. No provider is contacted until the user sends a question.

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
	title.text = "Ask   ·   Read only"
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
	for control in [choose, provider, model, draft, reset, dismiss, send, include_canvas]:
		for key in ["font_color", "font_hover_color", "font_focus_color", "font_pressed_color", "caret_color", "icon_normal_color"]:
			control.add_theme_color_override(key, ink)
		control.add_theme_color_override("font_placeholder_color", muted)
		control.add_theme_color_override("font_disabled_color", muted)
		if control != include_canvas:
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
	if busy:
		_stop()
	include_canvas.button_pressed = false
	panel.hide()

func is_open() -> bool:
	return panel.visible

func _exit_tree() -> void:
	bridge.shutdown()

func _select_folder(path: String) -> void:
	if busy or path == workspace:
		return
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

func _unhandled_key_input(event: InputEvent) -> void:
	if not is_open():
		return
	var focus := get_viewport().gui_get_focus_owner()
	if event.keycode == KEY_ESCAPE and event.pressed:
		close()
		get_viewport().set_input_as_handled()
	elif focus and panel.is_ancestor_of(focus):
		get_viewport().set_input_as_handled()

func _running(active: bool) -> void:
	busy = active
	set_process(active)
	for button in [choose, provider, reset, include_canvas]:
		button.disabled = active
	model.editable = not active
	send.text = "Stop" if active else "Send"
	send.tooltip_text = "Stop this reply" if active else "Send  ·  Ctrl/Cmd + Enter"

func _note(value: String, color: Color) -> void:
	transcript.push_color(color)
	transcript.add_text(value + "\n")
	transcript.pop()

func _submit() -> void:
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
	prompt += "Question:\n" + draft.text
	var error := bridge.start(workspace, provider.text, model.text, prompt)
	if not error.is_empty():
		app._message(error, true)
		return
	if scope != next_scope:
		_clear()
		scope = next_scope
	question = draft.text
	response = ""
	failure = ""
	_note("You   ·   Canvas brief" if attached else "You", accent)
	transcript.add_text(question + "\n\n")
	_note(provider.text + "   ·   " + model.text.strip_edges(), muted)
	include_canvas.button_pressed = false
	draft.clear()
	draft.grab_focus()
	status.text = "Waiting for reply…"
	_running(true)

func _process(_delta: float) -> void:
	var raw := bridge.poll()
	if raw.is_empty():
		return
	var event: Dictionary = JSON.parse_string(raw)
	if event.text:
		response += event.text
		transcript.add_text(event.text)
		status.text = "Replying…"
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
		status.text = "Reply complete"
	else:
		_note(problem + "\n", muted)
		status.text = "Stopped" if problem == "Stopped" else "Couldn’t complete reply"
		# Preserve a new draft typed while the previous response streamed.
		if draft.text.is_empty():
			draft.text = question
			draft.set_caret_line(draft.get_line_count() - 1)
			draft.set_caret_column(draft.get_line(draft.get_caret_line()).length())
	question = ""
	response = ""
	_running(false)
