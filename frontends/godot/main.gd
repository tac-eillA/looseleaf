extends Control

const MINT := Color("#9be4c3")
const MUTED := Color("#a7afb9")
const INK := [0x9be4c3, 0xffbc90, 0xbcaaff, 0xf4f3ec]
const HINTS := {
	"select": "Drag cards to move  ·  Double-click to edit  ·  Space + drag to pan",
	"pan": "Drag to pan  ·  Scroll to zoom",
	"ink": "Draw with mouse or pen  ·  V to select",
	"erase": "Drag across a stroke to erase it",
	"connect": "Choose a source card, then its destination",
}

var desk = preload("res://workbench.gd").new()
var commands = preload("res://commands.gd").new()
var space_at := Vector2.ZERO
var space_down := false
var run_button: Button
var graph := LooseleafGraph.new()
var canvas = preload("res://canvas.gd").new()
var title_label := Label.new()
var status := Label.new()
var zoom_label := Label.new()
var tools := {}
var tool := "select"
var pen_options := HBoxContainer.new()
var toast := Timer.new()
var dirty := false
var document_name := "Field recording"
var files := FileDialog.new()
var confirm := ConfirmationDialog.new()
var editor := ConfirmationDialog.new()
var heading := LineEdit.new()
var body := TextEdit.new()
var editing_id := ""

func _ready() -> void:
	get_window().min_size = Vector2i(1040, 560)
	OS.low_processor_usage_mode = true
	theme = Theme.new()
	theme.default_font_size = 14
	add_child(canvas)
	canvas.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	canvas.requested.connect(_apply)
	canvas.edit_requested.connect(_inspect)
	canvas.context_requested.connect(desk.context)
	canvas.wire_requested.connect(desk.wire)
	canvas.zoom_changed.connect(func(value): zoom_label.text = "%d%%" % roundi(value * 100))
	add_child(desk)
	desk.setup(self)
	add_child(commands)
	commands.setup(self)
	_header()
	_toolbar()
	_dialogs()
	add_child(toast)
	toast.one_shot = true
	toast.timeout.connect(_hint)
	_choose("select")
	_apply({"op": "demo"})
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--starter="):
			_proceed("example:" + arg.trim_prefix("--starter="))
	canvas.fit.call_deferred()
	if "--live" in OS.get_cmdline_user_args():
		_watch_canvas()

func _style(color: Color, radius := 9) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	box.set_content_margin_all(7)
	return box

func _bar(anchor: int, offset: Vector2) -> HBoxContainer:
	var panel := PanelContainer.new()
	add_child(panel)
	var box := _style(Color("#222529"), 14)
	box.set_border_width_all(1)
	box.border_color = Color("#393d43")
	box.shadow_size = 8
	box.shadow_color = Color(0, 0, 0, 0.18)
	panel.add_theme_stylebox_override("panel", box)
	panel.set_anchors_and_offsets_preset(anchor, PRESET_MODE_MINSIZE)
	if anchor != PRESET_TOP_LEFT:
		panel.grow_horizontal = GROW_DIRECTION_BOTH if anchor in [PRESET_CENTER_BOTTOM, PRESET_CENTER_TOP] else GROW_DIRECTION_BEGIN
	if anchor in [PRESET_BOTTOM_RIGHT, PRESET_CENTER_BOTTOM]:
		panel.grow_vertical = GROW_DIRECTION_BEGIN
	panel.position += offset
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 4)
	panel.add_child(row)
	return row

func _button(row: Container, caption: String, tip: String, action: Callable, icon_name := "") -> Button:
	var b := Button.new()
	b.text = caption
	b.tooltip_text = tip
	b.focus_mode = FOCUS_NONE
	b.mouse_default_cursor_shape = CURSOR_POINTING_HAND
	b.custom_minimum_size = Vector2(36, 36)
	if icon_name:
		b.icon = load("res://%s.svg" % (icon_name if icon_name in ["undo", "redo", "hand"] else "icons/" + icon_name))
		b.add_theme_constant_override("icon_max_width", 19)
		b.add_theme_constant_override("h_separation", 7)
	b.add_theme_stylebox_override("normal", _style(Color.TRANSPARENT))
	b.add_theme_stylebox_override("hover", _style(Color("#34393f")))
	b.add_theme_stylebox_override("pressed", _style(Color("#42484f")))
	b.pressed.connect(action)
	row.add_child(b)
	return b

func _header() -> void:
	var row := _bar(PRESET_TOP_LEFT, Vector2(18, 16))
	var brand := _button(row, "Looseleaf", "Canvases and examples", desk.home, "mark")
	brand.add_theme_color_override("icon_normal_color", MINT)
	row.add_child(VSeparator.new())
	title_label.add_theme_color_override("font_color", MUTED)
	title_label.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	title_label.custom_minimum_size.x = 113
	row.add_child(title_label)
	var center := _bar(PRESET_CENTER_TOP, Vector2(0, 16))
	_button(center, "Library", "Add a workflow or node  ·  L", library, "box")
	_button(center, "", "Canvas outline", outline, "graph")
	_button(center, "Brief", "Compile locally", brief, "note")
	center.add_child(VSeparator.new())
	run_button = _button(center, "Run canvas", "Run local functions  ·  Ctrl/Cmd Enter", run_canvas, "play")
	run_button.add_theme_stylebox_override("normal", _style(Color("#324b43")))
	run_button.add_theme_color_override("font_color", MINT)
	run_button.add_theme_color_override("icon_normal_color", MINT)
	_button(center, "", "Commands  ·  Ctrl/Cmd K", commands.palette, "keyboard")
	var actions := _bar(PRESET_TOP_RIGHT, Vector2(-18, 16))
	_button(actions, "", "Undo  ·  Ctrl/Cmd Z", func(): _apply({"op":"undo"}), "undo")
	_button(actions, "", "Redo  ·  Ctrl/Cmd Shift Z", func(): _apply({"op":"redo"}), "redo")
	actions.add_child(VSeparator.new())
	_button(actions, "", "New canvas", func(): _replace("new"), "file-plus")
	_button(actions, "Open", "Open graph JSON", func(): _replace("open"))
	_button(actions, "Save as", "Save a graph copy", _save, "save")

func _toolbar() -> void:
	var row := _bar(PRESET_CENTER_BOTTOM, Vector2(0, -42))
	for item in [["select","Select  ·  V","select"], ["pan","Pan  ·  H","hand"],
			["ink","Draw  ·  B","pen"], ["erase","Erase  ·  E","eraser"],
			["connect","Connect  ·  C","link"]]:
		tools[item[0]] = _button(row, "", item[1], _choose.bind(item[0]), item[2])
	row.add_child(pen_options)
	canvas.ink_width = 4.0
	canvas.ink_color = INK[0]
	for color in INK:
		var swatch := _button(pen_options, "●", "Pen colour", _set_color.bind(color))
		swatch.add_theme_font_size_override("font_size", 21)
		swatch.add_theme_color_override("font_color", Color.hex((color << 8) | 255))
	row.add_child(VSeparator.new())
	_button(row, "Note", "New note  ·  N", _edit.bind({}), "note")
	var zoom := _bar(PRESET_BOTTOM_RIGHT, Vector2(-18, -42))
	_button(zoom, "−", "Zoom out", canvas.zoom_by.bind(0.8))
	zoom_label.custom_minimum_size.x = 46
	zoom_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	zoom.add_child(zoom_label)
	_button(zoom, "+", "Zoom in", canvas.zoom_by.bind(1.25))
	_button(zoom, "", "Fit canvas  ·  F", canvas.fit, "fit")
	add_child(status)
	status.set_anchors_and_offsets_preset(PRESET_BOTTOM_WIDE)
	status.offset_top = -35
	status.offset_bottom = -9
	status.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	status.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	status.mouse_filter = MOUSE_FILTER_IGNORE
	status.add_theme_font_size_override("font_size", 13)

func _set_color(value: int) -> void:
	canvas.ink_color = value

func _choose(name_of_tool: String) -> void:
	tool = name_of_tool
	canvas.set_tool(tool)
	pen_options.visible = tool == "ink"
	for key in tools:
		var b: Button = tools[key]
		b.add_theme_stylebox_override("normal", _style(Color("#324b43") if key == tool else Color.TRANSPARENT))
		b.add_theme_color_override("icon_normal_color", MINT if key == tool else Color("#dadfe5"))
	_hint()

func _hint() -> void:
	status.text = HINTS[tool]
	status.add_theme_color_override("font_color", MUTED)

func _message(text: String, error := false) -> void:
	status.text = text
	status.add_theme_color_override("font_color", Color("#ffac97") if error else MINT)
	toast.start(5.0 if error else 2.5)

func _apply(command: Dictionary) -> bool:
	var error := str(graph.command(JSON.stringify(command, "", true, true)))
	if error:
		_message(error, true)
		return false
	var op: String = command.op
	if op != "save":
		var data: Dictionary = JSON.parse_string(graph.snapshot())
		canvas.set_graph(data)
		desk.changed(data)
		if op in ["add", "duplicate", "template"]:
			canvas.select_node(data.nodes.back().id)
	if op in ["new", "demo", "open"]:
		document_name = command.get("path", "Field recording" if op == "demo" else "Untitled").get_file()
		_choose("select")
		canvas.select_node("")
		canvas.fit()
	if op in ["open","save"]:
		desk.remember(command.path)
	if op == "save":
		document_name = command.path.get_file()
		_message("Saved " + document_name)
	dirty = op not in ["new", "demo", "open", "save"]
	title_label.text = "  " + document_name + ("  •" if dirty else "")
	title_label.tooltip_text = document_name
	return true

func library() -> void:
	desk.library()

func outline() -> void:
	desk.outline()

func brief() -> void:
	desk.brief()

func run_canvas() -> void:
	desk.run_canvas()

func _inspect(node: Dictionary) -> void:
	if node.get("code", "") != "":
		desk.inspect(node)
	else:
		_edit(node)

func _dialogs() -> void:
	add_child(files)
	files.access = FileDialog.ACCESS_FILESYSTEM
	files.filters = PackedStringArray(["*.json ; Looseleaf graph"])
	files.file_selected.connect(func(path):
		_apply({"op": "save" if files.file_mode == FileDialog.FILE_MODE_SAVE_FILE else "open", "path": path}))
	add_child(confirm)
	confirm.dialog_text = "Discard unsaved changes to this canvas?"
	confirm.ok_button_text = "Discard"
	add_child(editor)
	editor.dialog_hide_on_ok = false
	editor.ok_button_text = "Apply"
	var column := VBoxContainer.new()
	editor.add_child(column)
	column.add_theme_constant_override("separation", 10)
	column.add_child(heading)
	heading.placeholder_text = "Title"
	column.add_child(body)
	body.placeholder_text = "Write a note…"
	body.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	body.size_flags_vertical = SIZE_EXPAND_FILL
	editor.confirmed.connect(_submit)

func _edit(node: Dictionary) -> void:
	if not node.get("editable", true):
		_message("Linked cards are read-only in this prototype")
		return
	editing_id = node.get("id", "")
	editor.title = "New note" if node.is_empty() else "Edit card"
	heading.text = node.get("title", "")
	body.text = node.get("body", "")
	body.editable = node.get("editable", true)
	editor.popup_centered(Vector2i(470, 330))
	heading.grab_focus()
	heading.select_all()

func _submit() -> void:
	var cmd := {"title": heading.text, "body": body.text}
	if editing_id.is_empty():
		var pos: Vector2 = canvas.center_world() - canvas.CARD * 0.5
		cmd.merge({"op":"add", "x":pos.x, "y":pos.y})
	else:
		cmd.merge({"op":"edit", "id":editing_id})
	if _apply(cmd):
		editor.hide()
		_choose("select")
	else:
		editor.title = status.text.left(65)

func _save() -> void:
	files.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	files.current_file = document_name.get_basename().trim_suffix(".looseleaf") + ".looseleaf.json"
	files.popup_centered_ratio(0.75)

func _replace(op: String) -> void:
	if dirty:
		for connection in confirm.confirmed.get_connections():
			confirm.confirmed.disconnect(connection.callable)
		confirm.confirmed.connect(_proceed.bind(op), CONNECT_ONE_SHOT)
		confirm.popup_centered()
	else:
		_proceed(op)

func _proceed(op: String) -> void:
	match op:
		"quit": get_tree().quit()
		"open":
			files.file_mode = FileDialog.FILE_MODE_OPEN_FILE
			files.popup_centered_ratio(0.75)
		_:
			if op.begins_with("recent:"):
				_apply({"op":"open","path":op.trim_prefix("recent:")})
			elif op.begins_with("example:"):
				_apply({"op":"new"})
				var kit_id: String = op.trim_prefix("example:")
				for kit in JSON.parse_string(graph.catalog()).kits:
					if kit.id == kit_id:
						document_name = kit.title
						break
				desk._place("kits", kit_id)
			else:
				_apply({"op":op})

func _notification(what: int) -> void:
	if what == NOTIFICATION_WM_CLOSE_REQUEST:
		_replace("quit")

func _unhandled_key_input(event: InputEvent) -> void:
	if commands.is_open() or event.echo:
		return
	if event.keycode == KEY_SPACE:
		if event.pressed:
			space_down = true
			space_at = get_local_mouse_position()
		elif space_down and space_at.distance_to(get_local_mouse_position()) < 5:
			commands.wheel(space_at)
		space_down = event.pressed
		return
	if not event.pressed:
		return
	if event.is_command_or_control_pressed():
		match event.keycode:
			KEY_K: commands.palette()
			KEY_ENTER: run_canvas()
			KEY_Z: _apply({"op":"redo" if event.shift_pressed else "undo"})
			KEY_Y: _apply({"op":"redo"})
			KEY_S: _save()
			KEY_O: _replace("open")
			KEY_N: _replace("new")
			_: return
	else:
		match event.keycode:
			KEY_L: library()
			KEY_V: _choose("select")
			KEY_B: _choose("ink")
			KEY_C: _choose("connect")
			KEY_E: _choose("erase")
			KEY_H: _choose("pan")
			KEY_N: _edit({})
			KEY_F: canvas.fit()
			_: return
	get_viewport().set_input_as_handled()

# Optional local development loop. Recompile only the view, never the Rust session.
func _watch_canvas() -> void:
	var script: GDScript = canvas.get_script()
	var last := script.source_code
	while is_inside_tree():
		await get_tree().create_timer(0.45).timeout
		if not FileAccess.file_exists(script.resource_path):
			continue
		var source := FileAccess.get_file_as_string(script.resource_path)
		if source.is_empty() or source == last:
			continue
		last = source
		if _reload_canvas(source):
			_message("Canvas reloaded")
		else:
			_message("Canvas script error · check the terminal", true)

func _reload_canvas(source: String) -> bool:
	# Check syntax on a separate script so a partial save leaves the running view intact.
	var candidate := GDScript.new()
	candidate.source_code = source
	if candidate.reload() != OK:
		return false
	var script: GDScript = canvas.get_script()
	script.source_code = source
	if script.reload(true) != OK:
		return false
	canvas.queue_redraw()
	return true
