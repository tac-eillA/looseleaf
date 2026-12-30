extends Node
## Transient command surfaces. The host decides when a Space tap opens the wheel.

var app
var shade := ColorRect.new()
var search := LineEdit.new()
var panel := PanelContainer.new()
var results := VBoxContainer.new()
var scroll := ScrollContainer.new()
var ring := Panel.new()
var cancel := Button.new()
var hint := Label.new()
var ink: Color
var muted: Color
var paper: Color
var soft: Color
var edge: Color
var entries := []
var buttons: Array[Button] = []
var cursor := 0
var wheel_keys := []

func setup(host) -> void:
	app = host
	var layer := CanvasLayer.new()
	layer.layer = 10
	add_child(layer)
	layer.add_child(shade)
	shade.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	shade.theme = app.theme
	shade.hide()
	shade.gui_input.connect(func(event):
		if event is InputEventMouseButton and event.pressed:
			close())
	shade.resized.connect(close)
	shade.add_child(panel)
	panel.set_anchors_and_offsets_preset(Control.PRESET_CENTER)
	panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	panel.grow_vertical = Control.GROW_DIRECTION_BOTH
	var column := VBoxContainer.new()
	panel.add_child(column)
	column.add_child(search)
	search.placeholder_text = "Search commands and cards…"
	search.clear_button_enabled = true
	search.custom_minimum_size = Vector2(508, 44)
	search.add_theme_stylebox_override("focus", StyleBoxEmpty.new())
	search.text_changed.connect(_filter)
	column.add_child(scroll)
	scroll.custom_minimum_size.y = 324
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.add_child(results)
	results.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	hint.text = "   ↑ ↓   Navigate       Enter   Choose       Esc   Close"
	hint.add_theme_font_size_override("font_size", 13)
	column.add_child(hint)
	shade.add_child(ring)
	ring.size = Vector2(224, 224)
	cancel.text = "×"
	cancel.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	cancel.add_theme_font_size_override("font_size", 19)
	cancel.focus_mode = Control.FOCUS_NONE
	cancel.size = Vector2(38, 38)
	cancel.position = (ring.size - cancel.size) * 0.5
	cancel.pressed.connect(close)
	ring.add_child(cancel)

func _theme() -> void:
	shade.theme = app.theme
	paper = Color("#232529") if app.dark else Color.WHITE
	soft = Color("#373a40") if app.dark else Color("#ececec")
	edge = Color("#4b5056") if app.dark else Color("#d5d5d5")
	ink = Color("#f2f3f4") if app.dark else Color("#252525")
	muted = Color("#bcc3cc") if app.dark else Color("#626262")
	panel.add_theme_stylebox_override("panel", _surface(13))
	ring.add_theme_stylebox_override("panel", _surface(112))
	var circle := _surface(19)
	circle.bg_color = soft
	circle.shadow_size = 0
	circle.set_content_margin_all(0)
	cancel.add_theme_stylebox_override("normal", circle)
	cancel.add_theme_stylebox_override("hover", app._style(edge, 19))
	cancel.add_theme_stylebox_override("pressed", app._style(edge, 19))
	for state in ["font_color", "font_hover_color", "font_pressed_color"]:
		cancel.add_theme_color_override(state, ink)
	search.add_theme_stylebox_override("normal", app._style(soft))
	search.add_theme_color_override("font_color", ink)
	search.add_theme_color_override("caret_color", ink)
	search.add_theme_color_override("font_placeholder_color", muted)
	hint.add_theme_color_override("font_color", muted)

func _surface(radius: int) -> StyleBoxFlat:
	var box: StyleBoxFlat = app._style(paper, radius)
	box.set_border_width_all(1)
	box.border_color = edge
	box.corner_detail = 32
	box.shadow_color = Color(0, 0, 0, 0.12)
	box.shadow_offset = Vector2(0, 4)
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
		["Pen", app.settings.hint("Pen"), "pen", app._choose.bind("ink")],
		["Erase", app.settings.hint("Erase"), "eraser", app._choose.bind("erase")],
		["Capture", app.settings.hint("Capture"), "capture", app.capture],
		["Fit canvas", app.settings.hint("Fit canvas"), "fit", app.canvas.fit],
		["New note", app.settings.hint("New note"), "note", app._edit.bind({})],
		["Select", app.settings.hint("Select"), "select", app._choose.bind("select")],
	]

func palette() -> void:
	section("")

func section(category: String) -> void:
	close()
	_theme()
	shade.color = Color(0.08, 0.09, 0.10, 0.77)
	ring.hide()
	panel.show()
	shade.show()
	var mod := "⌘" if OS.get_name() == "macOS" else "Ctrl+"
	entries = [
		["Workspace", "", "mark", app.workspace],
		["Chat", "", "chat", app.chat],
		["Switch to light theme" if app.dark else "Switch to dark theme", "", "refresh", app.toggle_theme],
		["Canvases and examples", "", "home", app.desk.home],
		["Last results", "", "play", app.desk.show_last],
		["Attach image to selection", "", "image", app.desk.attach_selected],
		["Library", app.settings.hint("Library"), "mark", app.library],
		["Run canvas", mod + "Enter", "play", app.run_canvas],
		["Canvas outline", "", "graph", app.outline],
		["Compile brief", "", "note", app.brief],
		["New canvas", mod + "N", "file-plus", app._replace.bind("new")],
		["Open canvas", mod + "O", "note", app._replace.bind("open")],
		["Save as…", mod + "S", "save", app._save],
		["Undo", mod + "Z", "undo", app._apply.bind({"op":"undo"})],
		["Redo", mod + "Shift+Z", "redo", app._apply.bind({"op":"redo"})],
		["Pan", app.settings.hint("Pan"), "hand", app._choose.bind("pan")],
		["Connect", app.settings.hint("Connect"), "link", app._choose.bind("connect")],
	]
	entries.append_array(_tools())
	var groups := [
		["Edit", app.canvas, "select"],
		["View", app.navigation, "pen"],
		["Library", app.library_panel, "mark"],
		["Project", app.sidebar, "box"],
		["Agent", app.chat_panel, "chat"],
		["Media", app.media, "mic"],
		["Automation", app.automation, "refresh"],
		["Settings", app.settings, "keyboard"]
	]
	if not category.is_empty():
		entries.clear()
	search.placeholder_text = "Search commands and cards…" if category.is_empty() else "Search " + category.to_lower() + " commands…"
	for group in groups:
		if category != "" and category != group[0]:
			continue
		if group[1].has_method("actions"):
			for item in group[1].actions():
				entries.append([item[0], group[0], group[2], item[1]])
	if category in ["", "Edit"]:
		entries.append(["Arrange cards", "Edit", "graph", app._arrange])
		entries.append(["Inspector", "Edit", "note", app.inspect_panel])
	if category in ["", "View"]:
		entries.append(["Focus mode", "View", "fit", app._focus_mode])
		entries.append(["Canvas outline", "View", "graph", app.outline])
	if category == "":
		for card in app.desk.data.nodes:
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
		if not needle.is_empty() and item[0].findn(needle) < 0 and item[1].findn(needle) < 0 and (item.size() < 5 or item[4].findn(needle) < 0):
			continue
		var b := _entry(results, item)
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		b.clip_text = true
		if item[1]:
			var secondary := Label.new()
			secondary.text = item[1]
			secondary.add_theme_color_override("font_color", muted)
			secondary.add_theme_font_size_override("font_size", 13)
			b.add_child(secondary)
			secondary.set_anchors_and_offsets_preset(Control.PRESET_CENTER_RIGHT)
			secondary.position.x -= 12
			for state in ["normal", "hover", "pressed"]:
				b.get_theme_stylebox(state).content_margin_right = 115
		if buttons.size() >= 150:
			break
	if buttons.is_empty():
		var empty := _entry(results, ["No matching commands or cards", "", "", close])
		empty.disabled = true
	else:
		_highlight(0)

func wheel(at: Vector2) -> void:
	close()
	_theme()
	shade.color = Color.TRANSPARENT
	panel.hide()
	ring.show()
	shade.show()
	ring.position = (at - ring.size * 0.5).clamp(Vector2.ZERO, shade.size - ring.size)
	var tools := _tools()
	wheel_keys = tools.map(func(item): return item[1])
	for i in tools.size():
		var b := _entry(ring, tools[i])
		b.text = ["Pen", "Erase", "Capture", "Fit", "Note", "Select"][i]
		b.add_theme_font_size_override("font_size", 11)
		b.add_theme_constant_override("icon_max_width", 16)
		b.add_theme_constant_override("h_separation", 2)
		b.add_theme_constant_override("v_separation", 2)
		for state in ["normal", "hover", "pressed"]:
			var box := b.get_theme_stylebox(state)
			box.set_content_margin_all(2)
			box.content_margin_top = 7
			box.set_corner_radius_all(16)
		b.expand_icon = true
		b.icon_alignment = HORIZONTAL_ALIGNMENT_CENTER
		b.vertical_icon_alignment = VERTICAL_ALIGNMENT_TOP
		b.size = Vector2(56, 46)
		b.position = (ring.size - b.size) * 0.5 + Vector2.UP.rotated(i * TAU / tools.size()) * 75
	var current := ["ink", "erase", "capture", "", "", "select"].find(app.tool)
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
		b.icon = load("res://%s.svg" % item[2]) if item[2] in ["hand", "undo", "redo"] else app.icon(item[2])
		b.add_theme_constant_override("icon_max_width", 18)
		b.add_theme_constant_override("h_separation", 11)
	b.add_theme_stylebox_override("normal", app._style(Color.TRANSPARENT))
	b.add_theme_stylebox_override("hover", app._style(soft))
	b.add_theme_stylebox_override("pressed", app._style(edge))
	for state in ["font_hover_color", "font_pressed_color", "icon_hover_color", "icon_pressed_color"]:
		b.add_theme_color_override(state, ink)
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
		var selected := i == cursor
		b.get_theme_stylebox("normal").bg_color = ink if selected else Color.TRANSPARENT
		b.add_theme_color_override("icon_normal_color", paper if selected else ink)
		b.add_theme_color_override("font_color", paper if selected else ink)
		if b.get_child_count():
			b.get_child(0).add_theme_color_override("font_color", paper if selected else muted)
	if panel.visible and cursor > 0:
		scroll.ensure_control_visible(buttons[cursor])
	elif panel.visible:
		scroll.scroll_vertical = 0

func _input(event: InputEvent) -> void:
	if not is_open() or not event is InputEventKey or not event.pressed:
		return
	var key: int = event.keycode
	var shortcut := -1
	if ring.visible:
		var stroke: String = app.settings.stroke(event)
		if stroke:
			shortcut = 3 if stroke == "0" else wheel_keys.find(stroke)
	if key == KEY_ESCAPE:
		close()
	elif key in [KEY_UP, KEY_DOWN, KEY_TAB] or (ring.visible and key in [KEY_LEFT, KEY_RIGHT]):
		var previous: bool = key in [KEY_LEFT, KEY_UP] or (key == KEY_TAB and event.shift_pressed)
		_highlight(cursor + (-1 if previous else 1))
	elif key in [KEY_ENTER, KEY_KP_ENTER] or shortcut >= 0:
		var index := cursor if key in [KEY_ENTER, KEY_KP_ENTER] else shortcut
		if not buttons[index].disabled and not event.echo:
			buttons[index].pressed.emit()
	elif panel.visible:
		return
	get_viewport().set_input_as_handled()

func _unhandled_key_input(_event: InputEvent) -> void:
	if is_open():
		get_viewport().set_input_as_handled()
