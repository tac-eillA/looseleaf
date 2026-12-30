extends Node
## Transient command surfaces. The host decides when a Space tap opens the wheel.

var app
var shade := ColorRect.new()
var search := LineEdit.new()
var panel := PanelContainer.new()
var results := VBoxContainer.new()
var scroll := ScrollContainer.new()
var ring := Panel.new()
var entries := []
var buttons: Array[Button] = []
var cursor := 0
const WHEEL_KEYS := [KEY_B, KEY_E, KEY_C, KEY_F, KEY_N, KEY_V]

func setup(host) -> void:
	app = host
	var layer := CanvasLayer.new()
	layer.layer = 10
	add_child(layer)
	layer.add_child(shade)
	shade.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	shade.color = Color(0.03, 0.04, 0.05, 0.54)
	shade.hide()
	shade.gui_input.connect(func(event):
		if event is InputEventMouseButton and event.pressed:
			close())
	shade.resized.connect(close)
	shade.add_child(panel)
	panel.add_theme_stylebox_override("panel", _surface(16))
	panel.set_anchors_and_offsets_preset(Control.PRESET_CENTER)
	panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	panel.grow_vertical = Control.GROW_DIRECTION_BOTH
	var column := VBoxContainer.new()
	panel.add_child(column)
	column.add_child(search)
	search.placeholder_text = "Search commands and cards…"
	search.clear_button_enabled = true
	search.custom_minimum_size = Vector2(508, 44)
	search.add_theme_stylebox_override("normal", app._style(Color("#17191c")))
	search.add_theme_stylebox_override("focus", StyleBoxEmpty.new())
	search.text_changed.connect(_filter)
	column.add_child(scroll)
	scroll.custom_minimum_size.y = 324
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.add_child(results)
	results.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	var hint := Label.new()
	hint.text = "   ↑ ↓   Navigate       Enter   Choose       Esc   Close"
	hint.add_theme_color_override("font_color", app.MUTED)
	hint.add_theme_font_size_override("font_size", 13)
	column.add_child(hint)
	shade.add_child(ring)
	ring.size = Vector2(304, 304)
	ring.add_theme_stylebox_override("panel", _surface(152))
	var cancel := Button.new()
	cancel.text = "×"
	cancel.add_theme_font_size_override("font_size", 23)
	cancel.add_theme_stylebox_override("normal", app._style(Color("#17191c"), 24))
	cancel.add_theme_stylebox_override("hover", app._style(Color("#42484f"), 24))
	cancel.focus_mode = Control.FOCUS_NONE
	cancel.size = Vector2(48, 48)
	cancel.position = (ring.size - cancel.size) * 0.5
	cancel.pressed.connect(close)
	ring.add_child(cancel)

func _surface(radius: int) -> StyleBoxFlat:
	var box: StyleBoxFlat = app._style(Color("#222529"), radius)
	box.set_border_width_all(1)
	box.border_color = Color("#454b52")
	box.shadow_color = Color(0, 0, 0, 0.32)
	box.shadow_size = 14
	box.set_content_margin_all(12)
	return box

func is_open() -> bool:
	return shade.visible

func close() -> void:
	shade.hide()
	entries.clear()
	_clear_buttons()

func _clear_buttons() -> void:
	for b in buttons:
		b.hide()
		b.queue_free()
	buttons.clear()
	cursor = 0

func _tools() -> Array:
	return [
		["Pen", "B", "pen", app._choose.bind("ink")],
		["Erase", "E", "eraser", app._choose.bind("erase")],
		["Connect", "C", "link", app._choose.bind("connect")],
		["Fit canvas", "F", "fit", app.canvas.fit],
		["New note", "N", "note", app._edit.bind({})],
		["Select", "V", "select", app._choose.bind("select")],
	]

func palette() -> void:
	close()
	ring.hide()
	panel.show()
	shade.show()
	var mod := "⌘" if OS.get_name() == "macOS" else "Ctrl+"
	entries = [
		["Canvases and examples", "", "mark", app.desk.home],
		["Last results", "", "play", app.desk.show_last],
		["Attach image to selection", "", "image", app.desk.attach_selected],
		["Library", "L", "mark", app.library],
		["Run canvas", mod + "Enter", "play", app.run_canvas],
		["Canvas outline", "", "graph", app.outline],
		["Compile brief", "", "note", app.brief],
		["New canvas", mod + "N", "file-plus", app._replace.bind("new")],
		["Open canvas", mod + "O", "note", app._replace.bind("open")],
		["Save as…", mod + "S", "save", app._save],
		["Undo", mod + "Z", "undo", app._apply.bind({"op":"undo"})],
		["Redo", mod + "Shift+Z", "redo", app._apply.bind({"op":"redo"})],
		["Pan", "H", "hand", app._choose.bind("pan")],
	]
	entries.append_array(_tools())
	for card in JSON.parse_string(app.graph.snapshot()).nodes:
		entries.append([card.title if card.title else "Untitled", "Jump to card", "note",
			_jump.bind(card.id), card.body.left(512)])
	search.clear()
	search.grab_focus()
	_filter("")

func _jump(id: String) -> void:
	app._choose("select")
	app.canvas.focus_node(id)

func _filter(query: String) -> void:
	_clear_buttons()
	scroll.scroll_vertical = 0
	var needle := query.strip_edges()
	for item in entries:
		if not needle.is_empty() and item[0].findn(needle) < 0 and (item.size() < 5 or item[4].findn(needle) < 0):
			continue
		var b := _entry(results, item)
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		b.clip_text = true
		if item[1]:
			var secondary := Label.new()
			secondary.text = item[1]
			secondary.add_theme_color_override("font_color", app.MUTED)
			secondary.add_theme_font_size_override("font_size", 13)
			b.add_child(secondary)
			secondary.set_anchors_and_offsets_preset(Control.PRESET_CENTER_RIGHT)
			secondary.position.x -= 12
			for state in ["normal", "hover", "pressed"]:
				b.get_theme_stylebox(state).content_margin_right = 115
		if buttons.size() >= 60:
			break
	if buttons.is_empty():
		var empty := _entry(results, ["No matching commands or cards", "", "", close])
		empty.disabled = true
	else:
		_highlight(0)

func wheel(at: Vector2) -> void:
	close()
	panel.hide()
	ring.show()
	shade.show()
	ring.position = (at - ring.size * 0.5).clamp(Vector2.ZERO, shade.size - ring.size)
	var tools := _tools()
	for i in tools.size():
		var b := _entry(ring, tools[i])
		b.text = ["Pen", "Erase", "Connect", "Fit", "Note", "Select"][i]
		b.add_theme_font_size_override("font_size", 14)
		b.icon_alignment = HORIZONTAL_ALIGNMENT_CENTER
		b.vertical_icon_alignment = VERTICAL_ALIGNMENT_TOP
		b.size = Vector2(82, 64)
		b.position = (ring.size - b.size) * 0.5 + Vector2.UP.rotated(i * TAU / tools.size()) * 93
	var current := ["ink", "erase", "connect", "", "", "select"].find(app.tool)
	_highlight(maxi(current, 0))

func _entry(parent: Control, item: Array) -> Button:
	var b := Button.new()
	parent.add_child(b)
	b.text = item[0]
	b.tooltip_text = item[0] + ("  ·  " + item[1] if item[1] else "")
	b.custom_minimum_size.y = 36
	b.focus_mode = Control.FOCUS_NONE
	b.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	if item[2]:
		var icon_path := "res://%s.svg" % (item[2] if item[2] in ["hand", "undo", "redo"] else "icons/" + item[2])
		b.icon = load(icon_path)
		b.add_theme_constant_override("icon_max_width", 18)
		b.add_theme_constant_override("h_separation", 11)
	b.add_theme_stylebox_override("normal", app._style(Color.TRANSPARENT))
	b.add_theme_stylebox_override("hover", app._style(Color("#34393f")))
	b.add_theme_stylebox_override("pressed", app._style(Color("#42484f")))
	b.pressed.connect(_invoke.bind(item[3]))
	buttons.append(b)
	return b

func _invoke(action: Callable) -> void:
	close()
	action.call()

func _highlight(index: int) -> void:
	cursor = posmod(index, buttons.size())
	for i in buttons.size():
		var b := buttons[i]
		b.get_theme_stylebox("normal").bg_color = Color("#324b43") if i == cursor else Color.TRANSPARENT
		b.add_theme_color_override("icon_normal_color", app.MINT if i == cursor else app.MUTED)
	if panel.visible and cursor > 0:
		scroll.ensure_control_visible(buttons[cursor])
	elif panel.visible:
		scroll.scroll_vertical = 0

func _input(event: InputEvent) -> void:
	if not is_open() or not event is InputEventKey or not event.pressed:
		return
	var key: int = event.keycode
	if key == KEY_ESCAPE:
		close()
	elif key in [KEY_UP, KEY_DOWN, KEY_TAB] or (ring.visible and key in [KEY_LEFT, KEY_RIGHT]):
		var previous: bool = key in [KEY_LEFT, KEY_UP] or (key == KEY_TAB and event.shift_pressed)
		_highlight(cursor + (-1 if previous else 1))
	elif key in [KEY_ENTER, KEY_KP_ENTER] or (ring.visible and key in WHEEL_KEYS):
		var index := cursor if key in [KEY_ENTER, KEY_KP_ENTER] else WHEEL_KEYS.find(key)
		if not buttons[index].disabled and not event.echo:
			buttons[index].pressed.emit()
	elif panel.visible:
		return
	get_viewport().set_input_as_handled()

func _unhandled_key_input(_event: InputEvent) -> void:
	if is_open():
		get_viewport().set_input_as_handled()
