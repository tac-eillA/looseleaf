extends Node
## The catalogue is rebuilt on open so it follows the active theme and Rust templates.
var app
var shade := ColorRect.new()
var panel: PanelContainer
var content: VBoxContainer
var footer: Label
var tabs: Array[Button] = []
var catalog: Dictionary
var paper: Color
var soft: Color
var line: Color
var ink: Color
var muted: Color
var entries := {}

func setup(host) -> void:
	app = host
	var layer := CanvasLayer.new()
	layer.layer = 9
	add_child(layer)
	layer.add_child(shade)
	shade.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	shade.color = Color(0.08, 0.09, 0.1, 0.77)
	shade.hide()
	shade.gui_input.connect(func(event):
		if event is InputEventMouseButton and event.pressed:
			close())

func is_open() -> bool:
	return shade.visible

func close() -> void:
	shade.hide()
	tabs.clear()
	entries.clear()
	if panel:
		panel.hide()
		panel.queue_free()
		panel = null

func _surface(background: Color, edge: Color, radius := 8) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = background
	box.border_color = edge
	box.set_border_width_all(0 if edge.a == 0 else 1)
	box.set_corner_radius_all(radius)
	box.corner_detail = 12
	return box

func _row(parent: Control, height: float, gap := 6) -> HBoxContainer:
	var row := HBoxContainer.new()
	row.custom_minimum_size.y = height
	row.add_theme_constant_override("separation", gap)
	parent.add_child(row)
	return row

func _gap(parent: Control, width := 0) -> void:
	var gap := Control.new()
	gap.custom_minimum_size.x = width
	if width == 0:
		gap.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	parent.add_child(gap)

func _label(parent: Control, value: String, secondary := false) -> Label:
	var label := Label.new()
	label.text = value
	label.add_theme_font_size_override("font_size", 12 if secondary else 13)
	label.add_theme_color_override("font_color", muted if secondary else ink)
	label.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	parent.add_child(label)
	return label

func _divider(parent: Control) -> void:
	var divider := ColorRect.new()
	divider.custom_minimum_size.y = 1
	divider.color = line
	parent.add_child(divider)

func _button(parent: Control, caption: String, callback: Callable) -> Button:
	var b := Button.new()
	b.text = caption
	b.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	b.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	b.add_theme_font_size_override("font_size", 12)
	for state in ["normal", "pressed", "hover", "focus"]:
		b.add_theme_color_override("font_color" if state == "normal" else "font_" + state + "_color", ink)
	b.add_theme_stylebox_override("normal", _surface(paper, Color.TRANSPARENT))
	b.add_theme_stylebox_override("hover", _surface(soft, ink))
	b.add_theme_stylebox_override("pressed", _surface(soft, ink))
	b.add_theme_stylebox_override("focus", _surface(Color.TRANSPARENT, ink))
	b.pressed.connect(callback)
	parent.add_child(b)
	return b

func open() -> void:
	close()
	paper = Color("#232529") if app.dark else Color.WHITE
	soft = Color("#303337") if app.dark else Color("#f4f4f4")
	line = Color("#4b5056") if app.dark else Color("#d5d5d5")
	ink = Color("#f2f3f4") if app.dark else Color("#202020")
	muted = Color("#c2c6ca") if app.dark else Color("#494949")
	catalog = JSON.parse_string(app.graph.catalog())
	panel = PanelContainer.new()
	shade.add_child(panel)
	var frame := _surface(paper, line, 13)
	frame.shadow_size = 44
	frame.shadow_color = Color(0, 0, 0, 0.2)
	panel.add_theme_stylebox_override("panel", frame)
	panel.set_anchors_and_offsets_preset(Control.PRESET_CENTER)
	panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	panel.grow_vertical = Control.GROW_DIRECTION_BOTH
	panel.custom_minimum_size = Vector2(644, 454)
	panel.theme = app.theme
	var column := VBoxContainer.new()
	column.add_theme_constant_override("separation", 0)
	panel.add_child(column)
	var header := _row(column, 47)
	_gap(header, 9)
	_label(header, "Library")
	_gap(header, 6)
	for name in ["Nodes", "Functions"]:
		var tab := _button(header, name, _page.bind(name))
		tab.custom_minimum_size = Vector2(63 if name == "Nodes" else 80, 29)
		tabs.append(tab)
	_gap(header)
	var dismiss := _button(header, "×", close)
	dismiss.tooltip_text = "Close  ·  Esc"
	dismiss.custom_minimum_size = Vector2(32, 32)
	dismiss.add_theme_font_size_override("font_size", 20)
	_gap(header, 6)
	_divider(column)
	var pad := MarginContainer.new()
	for side in ["left", "right", "top"]:
		pad.add_theme_constant_override("margin_" + side, 20)
	pad.size_flags_vertical = Control.SIZE_EXPAND_FILL
	column.add_child(pad)
	content = VBoxContainer.new()
	content.add_theme_constant_override("separation", 14)
	pad.add_child(content)
	_divider(column)
	var bar := _row(column, 55)
	_gap(bar, 10)
	footer = _label(bar, "", true)
	shade.show()
	_page("Nodes")

func _page(section: String) -> void:
	for tab in tabs:
		tab.add_theme_stylebox_override("normal", _surface(soft, line, 7) if tab.text == section else _surface(paper, Color.TRANSPARENT))
	for child in content.get_children():
		content.remove_child(child)
		child.queue_free()
	entries.clear()
	if section == "Nodes":
		var heading := _row(content, 35)
		var text := VBoxContainer.new()
		text.add_theme_constant_override("separation", 0)
		heading.add_child(text)
		_label(text, "Examples")
		_label(text, "Add a workflow or customize a sample node.", true)
		_gap(heading)
		var create := _button(heading, "＋  New node", _new_node)
		create.custom_minimum_size = Vector2(104, 33)
		create.add_theme_stylebox_override("normal", _surface(soft, ink, 7))
		var grid := GridContainer.new()
		grid.columns = 2
		grid.add_theme_constant_override("h_separation", 12)
		grid.add_theme_constant_override("v_separation", 14)
		content.add_child(grid)
		for id in ["daily-reading-plan", "learn-topic", "clean-list", "estimate-reading"]:
			for kit in catalog.kits:
				if kit.id == id:
					_card(grid, "kits", kit)
		_label(content, "Basic nodes")
		footer.text = "Choose a workflow or node to add a copy to this canvas."
	else:
		var search := LineEdit.new()
		search.placeholder_text = "Search function templates…"
		search.clear_button_enabled = true
		search.custom_minimum_size.y = 36
		search.add_theme_color_override("font_color", ink)
		search.add_theme_color_override("font_placeholder_color", muted)
		search.add_theme_color_override("caret_color", ink)
		var style := _surface(soft, line)
		style.set_content_margin_all(8)
		search.add_theme_stylebox_override("normal", style)
		search.add_theme_stylebox_override("focus", StyleBoxEmpty.new())
		content.add_child(search)
		search.text_changed.connect(_filter)
		search.text_submitted.connect(_first)
		search.grab_focus()
		footer.text = "Place a function, then double-click its card to edit its inputs and code."
	var scroll := ScrollContainer.new()
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	scroll.follow_focus = true
	content.add_child(scroll)
	var list := VBoxContainer.new()
	list.add_theme_constant_override("separation", 14)
	list.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.add_child(list)
	var templates: Array = catalog.templates
	for index in templates.size():
		if templates[index].title == "Clamp value":
			templates.push_front(templates.pop_at(index))
			break
	for item in templates:
		if section == "Functions" and item.id.begins_with("basic-"):
			continue
		_card(list, "templates", item)

func _card(parent: Control, group: String, entry: Dictionary) -> void:
	var kit := group == "kits"
	var b := _button(parent, "", _place.bind(group, entry.id))
	b.custom_minimum_size = Vector2(0, 66 if kit else 60)
	b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	b.tooltip_text = entry.title + "\n" + entry.description
	b.add_theme_stylebox_override("normal", _surface(soft if kit else paper, ink if entry.id == "learn-topic" else line))
	var icon := TextureRect.new()
	icon.texture = app.icon("graph" if kit else ("note" if entry.id.begins_with("basic-") else "code"))
	icon.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	icon.mouse_filter = Control.MOUSE_FILTER_IGNORE
	icon.modulate = ink
	b.add_child(icon)
	icon.size = Vector2(16, 16)
	icon.position = Vector2(13, 15 if kit else 22)
	var right := _label(b, "+" if kit else "›", not kit)
	right.add_theme_font_size_override("font_size", 19)
	right.set_anchors_and_offsets_preset(Control.PRESET_TOP_RIGHT)
	right.position += Vector2(-15, 9 if kit else 17)
	for desc in [false, true]:
		var label := _label(b, entry.description if desc else entry.title, desc)
		if desc and entry.id == "Clamp value":
			label.text = "Offline example  ·  value, minimum, maximum   →   result, changed"
		label.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		label.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE)
		label.offset_left = (13 if desc else 37) if kit else 43
		label.offset_right = -12 if desc and kit else -35
		label.position.y = (34 if desc else 13) if kit else (30 if desc else 12)
	entries[b] = (entry.title + " " + entry.description).to_lower()

func _new_node() -> void:
	close()
	app.desk.new_function()

func _place(group: String, id: String) -> void:
	close()
	app.desk._place(group, id)

func _filter(query: String) -> void:
	var found := false
	for button in entries:
		button.visible = entries[button].contains(query.strip_edges().to_lower())
		found = found or button.visible
	footer.text = "Press Enter to add the first match." if found else "No matching functions."

func _first(_query: String) -> void:
	for button in entries:
		if button.visible:
			button.pressed.emit()
			return

func _input(event: InputEvent) -> void:
	if is_open() and event is InputEventKey and event.pressed and event.keycode == KEY_ESCAPE:
		get_viewport().set_input_as_handled()
		close()

func _unhandled_key_input(_event: InputEvent) -> void:
	if is_open():
		get_viewport().set_input_as_handled()
