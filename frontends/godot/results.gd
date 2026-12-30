extends Node

var app
var shade := ColorRect.new()
var panel := PanelContainer.new()
var results: Array = []
var error := ""
var selected := 0
var feedback: Label
var ink: Color
var muted: Color
var line: Color
var paper: Color
var warning: Color

func setup(host) -> void:
	app = host
	var layer := CanvasLayer.new()
	layer.layer = 9
	add_child(layer)
	layer.add_child(shade)
	shade.hide()
	shade.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	shade.color = Color(0.04, 0.05, 0.06, 0.75)
	shade.gui_input.connect(func(event):
		if event is InputEventMouseButton and event.pressed and event.button_index == MOUSE_BUTTON_LEFT:
			close())
	shade.add_child(panel)
	panel.mouse_filter = Control.MOUSE_FILTER_STOP
	shade.resized.connect(_layout)

func _layout() -> void:
	panel.size = Vector2(736, 728).min(shade.size - Vector2(48, 64))
	panel.position = ((shade.size - panel.size) * 0.5).round()

func is_open() -> bool:
	return shade.visible

func close() -> void:
	shade.hide()
	results = []

func _input(event: InputEvent) -> void:
	if is_open() and event is InputEventKey and event.pressed and event.keycode == KEY_ESCAPE:
		get_viewport().set_input_as_handled()
		close()

func open(report: Dictionary) -> void:
	results = report.get("results", [])
	error = report.get("error", "")
	ink = Color("#efefef") if app.dark else Color("#202020")
	muted = Color("#b9bbc0") if app.dark else Color("#505050")
	line = Color("#414347") if app.dark else Color("#e5e5e5")
	paper = Color("#202124") if app.dark else Color.WHITE
	warning = Color("#ffad98") if app.dark else Color("#aa3426")
	panel.theme = app.theme
	var frame := _box(paper, 14)
	frame.shadow_color = Color(0, 0, 0, 0.24)
	frame.shadow_size = 28
	frame.shadow_offset = Vector2(0, 10)
	panel.add_theme_stylebox_override("panel", frame)
	shade.show()
	_show_result(results.size() - 1)

func _box(color: Color, radius := 6) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	box.border_color = line
	box.set_border_width_all(1)
	return box

func _inset(parent: Control, x: int, y: int) -> MarginContainer:
	var margin := MarginContainer.new()
	parent.add_child(margin)
	margin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	for side in ["left", "right", "top", "bottom"]:
		margin.add_theme_constant_override("margin_" + side, x if side in ["left", "right"] else y)
	return margin

func _row(parent: Control) -> HBoxContainer:
	var row := HBoxContainer.new()
	parent.add_child(row)
	row.add_theme_constant_override("separation", 8)
	return row

func _label(parent: Control, value: String, pixels: int, color: Color) -> Label:
	var label := Label.new()
	parent.add_child(label)
	label.text = value
	label.add_theme_font_size_override("font_size", pixels)
	label.add_theme_color_override("font_color", color)
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	return label

func _paragraph(parent: Control, value: String, color: Color) -> void:
	var text := RichTextLabel.new()
	parent.add_child(text)
	text.fit_content = true
	text.scroll_active = false
	text.selection_enabled = true
	text.add_theme_color_override("default_color", color)
	text.add_theme_font_size_override("normal_font_size", 15)
	text.add_theme_constant_override("line_separation", -1)
	text.add_text(value)

func _space(parent: Control, height: int) -> void:
	var spacer := Control.new()
	parent.add_child(spacer)
	spacer.custom_minimum_size.y = height

func _rule(parent: Control) -> void:
	var divider := ColorRect.new()
	parent.add_child(divider)
	divider.color = line
	divider.custom_minimum_size.y = 1

func _style_button(button: Button, primary := false) -> void:
	var foreground := paper if primary else ink
	var background := ink if primary else paper.lerp(ink, 0.055)
	var normal := _box(background)
	normal.border_color = ink if primary else paper.lerp(ink, 0.18)
	normal.content_margin_left = 11
	normal.content_margin_right = 11
	button.add_theme_stylebox_override("normal", normal)
	var hover := normal.duplicate() as StyleBoxFlat
	hover.bg_color = background.lerp(foreground, 0.1)
	button.add_theme_stylebox_override("hover", hover)
	button.add_theme_stylebox_override("pressed", hover)
	for state in ["font_color", "font_hover_color", "font_pressed_color", "font_focus_color",
			"icon_normal_color", "icon_hover_color", "icon_pressed_color", "icon_focus_color"]:
		button.add_theme_color_override(state, foreground)
	button.add_theme_font_size_override("font_size", 13)
	button.custom_minimum_size.y = 32
	button.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND

func _button(parent: Control, title: String, action: Callable, primary := false) -> Button:
	var button := Button.new()
	parent.add_child(button)
	button.text = title
	button.pressed.connect(action)
	_style_button(button, primary)
	return button

func _show_result(index: int) -> void:
	selected = index
	for child in panel.get_children():
		panel.remove_child(child)
		child.queue_free()
	var output: String = results[index].text if index >= 0 else ""
	var brief := _parse_brief(output)
	var column := VBoxContainer.new()
	panel.add_child(column)
	column.add_theme_constant_override("separation", 0)
	var header := _row(_inset(column, 16, 10))
	var title := "Run results"
	if brief:
		title = "Learning brief  ·  %s  ·  %s" % [brief.level, brief.duration]
	var caption := _label(header, "•  " + title, 15, ink)
	caption.max_lines_visible = 1
	caption.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	var dismiss := _button(header, "×", close)
	dismiss.tooltip_text = "Close (Esc)"
	dismiss.add_theme_font_size_override("font_size", 18)
	dismiss.custom_minimum_size = Vector2(28, 28)
	for state in ["normal", "hover", "pressed"]:
		dismiss.get_theme_stylebox(state).set_content_margin_all(0)
	_rule(column)
	var scroll := ScrollContainer.new()
	column.add_child(scroll)
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	var body := VBoxContainer.new()
	_inset(scroll, 22, 19).add_child(body)
	body.add_theme_constant_override("separation", 0)
	if error:
		_paragraph(body, error, warning)
		_space(body, 16)
	if brief:
		_render_brief(body, brief)
	elif index >= 0:
		_label(body, results[index].title, 22, ink)
		_space(body, 14)
		var failed := output.begins_with("Failed:") or output.begins_with("Blocked:")
		_paragraph(body, output if output else "No output.", warning if failed else ink)
	elif not error:
		_label(body, "Add a workflow from the Library to run local functions.", 15, muted)
	_rule(column)
	var footer := _row(_inset(column, 16, 11))
	if results.size() > 1:
		var picker := OptionButton.new()
		footer.add_child(picker)
		_style_button(picker)
		picker.add_theme_constant_override("modulate_arrow", 1)
		picker.fit_to_longest_item = false
		picker.clip_text = true
		picker.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		picker.tooltip_text = "Choose a card’s output"
		for result in results:
			picker.add_item(result.title)
		picker.select(index)
		picker.item_selected.connect(_show_result)
	feedback = _label(footer, "Review the draft before sending." if brief else "", 12, muted)
	feedback.max_lines_visible = 2
	feedback.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	if results.size() > 1:
		feedback.hide()
	if index < 0:
		_button(footer, "Open library", _library, true)
	else:
		_button(footer, "Show card", _focus.bind(results[index].id))
		var note := _button(footer, "Add output as note", _add_note)
		note.icon = app.icon("note")
		note.add_theme_constant_override("icon_max_width", 15)
		if brief:
			var draft := _button(footer, "Draft in Ask", _draft)
			draft.icon = app.icon("chat")
			draft.add_theme_constant_override("icon_max_width", 15)
			draft.tooltip_text = "Append this brief to your draft for review before sending."
		_button(footer, "Copy brief" if brief else "Copy output", _copy, true)
	_layout()

func _library() -> void:
	close()
	app.library()

func _focus(id: String) -> void:
	close()
	app.desk._focus(id)

func _draft() -> void:
	var composer: TextEdit = app.chat_panel.draft
	var output: String = results[selected].text
	close()
	if not app.chat_panel.is_open():
		app.chat()
	composer.deselect()
	composer.set_caret_line(composer.get_line_count() - 1)
	composer.set_caret_column(composer.get_line(composer.get_caret_line()).length())
	composer.insert_text_at_caret(("" if composer.text.is_empty() else "\n\n") + output)
	composer.grab_focus()

func _copy() -> void:
	DisplayServer.clipboard_set(results[selected].text)
	feedback.text = "Copied"
	feedback.show()

func _add_note() -> void:
	var result: Dictionary = results[selected]
	for node in app.desk.data.nodes:
		if node.id == result.id:
			if app._apply({"op":"add", "title":result.title + " · Result", "body":result.text,
					"x":node.x, "y":node.y + 200}):
				_focus(app.desk.data.nodes.back().id)
			else:
				feedback.text = app.status.text
				feedback.show()
			return
	feedback.text = "Card no longer available"
	feedback.show()

# Match reading::Brief::text only. Edited Lua can produce arbitrary text, so
# keep malformed documents literal and never interpret their markup or links.
func _parse_brief(value: String) -> Dictionary:
	if not value.contains("\nCheck your understanding\n") or not value.contains("\nSources\n"):
		return {}
	var blocks := value.trim_suffix("\n").split("\n\n")
	if blocks.size() < 4 or blocks.size() > 18:
		return {}
	var intro := blocks[0].split("\n")
	if intro.size() != 2 or intro[0].strip_edges().is_empty():
		return {}
	var meta := intro[1].split(" · ")
	if meta.size() != 3 or not meta[1].ends_with(" min"):
		return {}
	var minutes := meta[1].trim_suffix(" min")
	if not minutes.is_valid_int() or minutes.to_int() < 1 or minutes.to_int() > 60:
		return {}
	var citations := blocks[-1].split("\n")
	if citations[0] != "Sources" or citations.size() < 3 or citations.size() > 31 or citations.size() % 2 == 0:
		return {}
	var sources := []
	var web := RegEx.create_from_string(r"^https?://(?:[a-zA-Z0-9-]+\.)+[a-zA-Z0-9-]+(?:[/?#][^\s\\\x00-\x1f\x7f]*)?$")
	for i in range(1, citations.size(), 2):
		var prefix := "[%d] " % (sources.size() + 1)
		if not citations[i].begins_with(prefix) or citations[i].length() <= prefix.length() or not web.search(citations[i+1]):
			return {}
		sources.append({"title": citations[i], "url": citations[i+1]})
	var questions := blocks[-2].split("\n")
	if questions[0] != "Check your understanding" or questions.size() > 6:
		return {}
	for i in range(1, questions.size()):
		if not questions[i].begins_with("• "):
			return {}
		questions[i] = questions[i].trim_prefix("• ")
	var sections := []
	var heading := RegEx.create_from_string(r"^.+ \[([1-9][0-9]?)\]$")
	for i in range(1, blocks.size() - 2):
		var parts := blocks[i].split("\n", true, 1)
		var match_heading := heading.search(parts[0])
		if parts.size() != 2 or not match_heading or match_heading.get_string(1).to_int() > sources.size():
			return {}
		sections.append(parts)
	return {"topic":intro[0], "level":meta[0], "duration":meta[1], "status":meta[2],
		"sections":sections, "questions":questions, "sources":sources}

func _render_brief(body: Control, brief: Dictionary) -> void:
	_label(body, brief.topic, 22, ink)
	_space(body, 9)
	_label(body, brief.status, 13, muted)
	for section in brief.sections:
		_space(body, 13)
		_label(body, section[0], 13, ink)
		_space(body, 5)
		_paragraph(body, section[1], ink)
		_space(body, 13)
		_rule(body)
	if brief.questions.size() > 1:
		_space(body, 13)
		_paragraph(body, "\n".join(brief.questions), ink)
	_space(body, 28)
	var sources := VBoxContainer.new()
	_inset(body, 6, 0).add_child(sources)
	var heading := _row(sources)
	_label(heading, "Sources", 16, ink)
	var count: int = brief.sources.size()
	var links := _label(heading, "1 link" if count == 1 else "%d links" % count, 12, muted)
	links.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	_label(sources, "Open a source to check its claims and context.", 13, muted)
	for source in brief.sources:
		var link := RichTextLabel.new()
		sources.add_child(link)
		link.fit_content = true
		link.scroll_active = false
		link.add_theme_font_size_override("normal_font_size", 14)
		link.add_theme_color_override("default_color", ink)
		link.push_meta(source.url, RichTextLabel.META_UNDERLINE_ON_HOVER, source.url)
		link.add_text(source.title + "  ↗")
		link.pop()
		link.meta_clicked.connect(func(url): OS.shell_open(url))
		_label(sources, source.url, 12, muted)
		_space(sources, 6)
