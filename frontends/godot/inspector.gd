extends Node

var app
var panel := PanelContainer.new()
var scroll: ScrollContainer
var content: VBoxContainer
var current := ""
var refresh := true
var dark := false
var drafts := {}
var fields := {}
var baseline := {}
var apply_button: Button
var revert_button: Button
var paper: Color
var ink: Color
var muted: Color
var line: Color
var soft: Color

func setup(host) -> void:
	app = host
	var layer := CanvasLayer.new()
	layer.layer = 3
	add_child(layer)
	layer.add_child(panel)
	panel.hide()
	panel.mouse_force_pass_scroll_events = false
	panel.set_anchors_preset(Control.PRESET_TOP_RIGHT)
	app.resized.connect(_resize)
	set_process(false)

func is_open() -> bool:
	return panel.visible

func open() -> void:
	panel.show()
	set_process(true)
	_process(0)

func close() -> void:
	panel.hide()
	set_process(false)

# Rebuild on the next frame, after selection updates and any chained commands.
func changed(reset_document := false) -> void:
	if reset_document:
		drafts.clear()
		fields.clear()
		baseline.clear()
	refresh = true

func _process(_delta: float) -> void:
	var id: String = app.canvas.selected_id()
	if not refresh and id == current and dark == app.dark:
		return
	refresh = false
	var offset := scroll.scroll_vertical if scroll and current == id else 0
	current = id
	dark = app.dark
	paper = Color("#202020") if dark else Color.WHITE
	ink = Color("#f4f4f4") if dark else Color("#181818")
	muted = Color("#b1b1b1") if dark else Color("#575757")
	line = Color("#474747") if dark else Color("#d3d3d3")
	soft = Color("#161616") if dark else Color("#f4f4f4")
	fields.clear()
	baseline.clear()
	for child in panel.get_children():
		panel.remove_child(child)
		child.queue_free()
	var nodes := {}
	for item in app.desk.data.nodes:
		nodes[item.id] = item
	var node: Dictionary = nodes.get(id, {})
	var frame := _box(paper, line, 12)
	frame.shadow_size = 16
	frame.shadow_offset = Vector2(0, 4)
	frame.shadow_color = Color(0, 0, 0, 0.16)
	panel.add_theme_stylebox_override("panel", frame)
	var column := _column(panel, 0)
	_header(_row(column, 52), node)
	_divider(column)
	scroll = ScrollContainer.new()
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.follow_focus = true
	column.add_child(scroll)
	content = _column(_padding(scroll, 14), 9)
	if node.is_empty():
		_overview()
	else:
		_card(node, nodes)
	_divider(column)
	var footer := _row(column, 54)
	if not node.is_empty():
		_button(footer, "More…", func(): app.desk.context(node, panel.get_global_mouse_position()))
	revert_button = _button(footer, "Revert", _revert)
	apply_button = _button(footer, "Apply", _apply, true)
	_update_buttons()
	_resize()
	scroll.set_deferred("scroll_vertical", offset)

func _resize() -> void:
	var height := 472 if current.is_empty() else 506
	panel.size = Vector2(minf(288, app.size.x - 32), minf(height, app.size.y - 152))
	panel.position = Vector2(app.size.x - panel.size.x - 16, 76)

func _header(row: HBoxContainer, node: Dictionary) -> void:
	var kind := str(node.get("kind", "")).to_lower()
	var glyph := TextureRect.new()
	glyph.texture = app.icon({"function":"code", "system":"box", "note":"note"}.get(kind, "graph"))
	glyph.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	glyph.custom_minimum_size = Vector2(18, 18)
	glyph.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	glyph.modulate = {
		"function":Color("#98c3f1") if dark else Color("#1c528a"),
		"system":Color("#7adabe") if dark else Color("#126347"),
		"note":Color("#f6c18b") if dark else Color("#794611"),
	}.get(kind, ink)
	row.add_child(glyph)
	var title := "Canvas details"
	if not node.is_empty():
		title = "Executable · LuaJIT" if node.get("code", "") else "Planning · " + kind.capitalize()
	_label(row, title, 14)
	var dismiss := _button(row, "×", close)
	dismiss.size_flags_horizontal = Control.SIZE_SHRINK_END
	dismiss.custom_minimum_size.x = 30
	dismiss.add_theme_font_size_override("font_size", 19)
	dismiss.add_theme_stylebox_override("normal", StyleBoxEmpty.new())
	dismiss.tooltip_text = "Close inspector"

func _overview() -> void:
	var data: Dictionary = app.desk.data
	var images := {}
	for node in data.nodes:
		for id in node.images:
			images[id] = true
	var stats := HBoxContainer.new()
	content.add_child(stats)
	for metric in [["Nodes", data.nodes.size()], ["Wires", data.edges.size()], ["Images", images.size()]]:
		var cell := _column(stats, 1)
		_label(cell, str(metric[1]), 20).horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		_label(cell, metric[0]).horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_divider(content)
	_label(content, "Build instruction")
	_field("instruction", data.get("instruction", ""), true, 124)
	_label(content, "Arrange and navigate")
	var actions := HBoxContainer.new()
	content.add_child(actions)
	_button(actions, "Auto-layout", func(): app._apply({"op":"arrange"}))
	_button(actions, "Fit canvas", app.canvas.fit)
	_label(content, "Sketch · %d %s" % [data.strokes.size(), "stroke" if data.strokes.size() == 1 else "strokes"])

func _card(node: Dictionary, nodes: Dictionary) -> void:
	var writable: bool = node.get("editable", true)
	if not writable:
		_label(content, "Linked card · Read-only")
	_label(content, "Title")
	_field("title", node.title, writable, 36)
	_label(content, "Description")
	_field("body", node.body, writable, 204 if node.inputs.is_empty() else 92)
	var connected := {}
	var edges := []
	for edge in app.desk.data.edges:
		if edge.to == current:
			connected[edge.get("input", "")] = true
		if edge.to == current or edge.from == current:
			edges.append(edge)
	for pin in node.get("input_order", node.inputs.keys()):
		var wired := connected.has(pin)
		_label(content, pin + (" · Connected" if wired else ""))
		_field("input/" + pin, node.inputs[pin], writable and not wired, 70)
	if node.get("code", "") and writable:
		_button(content, "Edit function", app.desk._code.bind(node))
	_divider(content)
	_label(content, "Images · %d attached" % node.images.size())
	if node.images.size():
		_button(content, "View or remove images", app.desk.gallery.bind(node))
	_button(content, "Attach image…", app.desk.attach.bind(current))
	_divider(content)
	_label(content, "Connections · %d" % edges.size())
	for edge in edges:
		var incoming: bool = edge.to == current
		var peer: Dictionary = nodes.get(edge.from if incoming else edge.to, {})
		var pin: String = edge.get("input" if incoming else "output", "")
		var text := ("From " if incoming else "To ") + str(peer.get("title", "Removed node"))
		if pin:
			text += " · " + pin
		var row := HBoxContainer.new()
		content.add_child(row)
		_label(row, text, 13).tooltip_text = text
		var disconnect_button := _button(row, "×", app._apply.bind({"op":"disconnect", "id":edge.id}))
		disconnect_button.size_flags_horizontal = Control.SIZE_SHRINK_END
		disconnect_button.custom_minimum_size.x = 32
		disconnect_button.tooltip_text = "Disconnect " + text

func _field(key: String, value: String, editable: bool, height: int) -> void:
	var field
	if key == "title":
		field = LineEdit.new()
	else:
		field = TextEdit.new()
		field.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	field.custom_minimum_size.y = height
	field.editable = editable
	field.text = drafts.get(current, {}).get(key, value) if editable else value
	field.add_theme_font_size_override("font_size", 14 if key == "title" else 13)
	field.add_theme_color_override("font_color", ink)
	field.add_theme_color_override("font_readonly_color", muted)
	field.add_theme_color_override("caret_color", ink)
	field.add_theme_color_override("selection_color", Color(0.3, 0.55, 0.85, 0.4))
	for state in ["normal", "read_only", "focus"]:
		var box := _box(Color.TRANSPARENT if state == "focus" else soft, ink if state == "focus" else line)
		box.set_content_margin_all(8)
		field.add_theme_stylebox_override(state, box)
	content.add_child(field)
	if editable:
		fields[key] = field
		baseline[key] = value
		field.text_changed.connect(func(_text = null): _edited(key))

# Only retain edited fields. Clean fields follow undo, external edits and rewiring.
func _edited(key: String) -> void:
	var draft: Dictionary = drafts.get_or_add(current, {})
	if fields[key].text == baseline[key]:
		draft.erase(key)
	else:
		draft[key] = fields[key].text
	_update_buttons()

func _update_buttons() -> void:
	var draft: Dictionary = drafts.get(current, {})
	revert_button.disabled = draft.is_empty()
	apply_button.disabled = not fields.keys().any(func(key): return draft.has(key))

func _revert() -> void:
	drafts.erase(current)
	changed()

func _apply() -> void:
	var draft: Dictionary = drafts.get(current, {})
	if current.is_empty():
		if draft.has("instruction") and app._apply({"op":"instruction", "text":draft.instruction}):
			drafts.erase(current)
			_update_buttons()
		return
	if fields.has("title") and (draft.has("title") or draft.has("body")):
		if not app._apply({"op":"edit", "id":current, "title":fields.title.text, "body":fields.body.text}):
			return
		draft.erase("title")
		draft.erase("body")
	var values := {}
	for key in draft:
		if key.begins_with("input/") and fields.has(key):
			values[key.trim_prefix("input/")] = draft[key]
	if values.size() and app._apply({"op":"inputs", "id":current, "values":values}):
		for pin in values:
			draft.erase("input/" + pin)
	_update_buttons()

func _box(fill: Color, edge: Color, radius := 7) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = fill
	box.border_color = edge
	box.set_border_width_all(1)
	box.set_corner_radius_all(radius)
	return box

func _padding(parent: Control, vertical := 0) -> MarginContainer:
	var pad := MarginContainer.new()
	pad.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	for side in ["left", "right", "top", "bottom"]:
		pad.add_theme_constant_override("margin_" + side, 16 if side in ["left", "right"] else vertical)
	parent.add_child(pad)
	return pad

func _column(parent: Control, gap: int) -> VBoxContainer:
	var column := VBoxContainer.new()
	column.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	column.add_theme_constant_override("separation", gap)
	parent.add_child(column)
	return column

func _row(parent: Control, height: int) -> HBoxContainer:
	var row := HBoxContainer.new()
	row.custom_minimum_size.y = height
	row.add_theme_constant_override("separation", 9)
	_padding(parent).add_child(row)
	return row

func _divider(parent: Control) -> void:
	var divider := ColorRect.new()
	divider.custom_minimum_size.y = 1
	divider.color = line
	parent.add_child(divider)

func _label(parent: Control, caption: String, size := 12) -> Label:
	var label := Label.new()
	label.text = caption
	label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	label.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	label.add_theme_font_size_override("font_size", size)
	label.add_theme_color_override("font_color", muted if size == 12 else ink)
	parent.add_child(label)
	return label

func _button(parent: Control, caption: String, action: Callable, primary := false) -> Button:
	var button := Button.new()
	button.text = caption
	button.custom_minimum_size.y = 32
	button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	button.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	button.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	button.add_theme_font_size_override("font_size", 13)
	for state in ["normal", "hover", "pressed", "disabled"]:
		var fill := ink if primary else paper
		if state == "disabled":
			fill = soft
		elif state != "normal":
			fill = fill.lerp(paper if primary else ink, 0.14)
		button.add_theme_stylebox_override(state, _box(fill, ink if primary and state != "disabled" else line))
		var color := paper if primary else ink
		button.add_theme_color_override("font_color" if state == "normal" else "font_" + state + "_color", muted if state == "disabled" else color)
	button.pressed.connect(action)
	parent.add_child(button)
	return button
