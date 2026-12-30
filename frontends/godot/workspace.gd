extends Node

# Only drafts in this directory are autosave targets. Opening a regular graph
# starts a fresh draft on the first edit, even if its filename matches one here.
const DRAFTS := "user://godot-drafts"
const SUFFIX := ".looseleaf.json"

var app
var panel := PanelContainer.new()
var rows: VBoxContainer
var field: LineEdit
var status: Label
var active := ""
var pending_name := ""
var unsaved := false
var local := DisplayServer.get_name() != "headless"
var ink: Color
var subdued: Color
var accent: Color
var selected: Color
var hover: Color

func setup(host) -> void:
	app = host
	add_child(panel)
	panel.hide()
	panel.set_anchors_and_offsets_preset(Control.PRESET_LEFT_WIDE)
	panel.offset_left = 18
	panel.offset_right = 268
	panel.offset_top = 80
	panel.offset_bottom = -92
	app.confirm.canceled.connect(func(): pending_name = "")

func is_open() -> bool:
	return panel.visible

func close() -> void:
	flush()
	panel.hide()

func _input(event: InputEvent) -> void:
	if is_open() and event is InputEventKey and event.pressed and event.keycode == KEY_ESCAPE:
		close()
		get_viewport().set_input_as_handled()

func changed(op: String) -> void:
	var named := op == "new" and pending_name != ""
	if op in ["demo", "new", "open"]:
		active = ""
		unsaved = false
		if op == "open" and local and not app.desk.recent.is_empty():
			var path: String = app.desk.recent[0]
			if path.get_base_dir() == ProjectSettings.globalize_path(DRAFTS) and path.ends_with(SUFFIX):
				active = path
		elif named:
			app.document_name = pending_name
			unsaved = true
		pending_name = ""
	elif op != "save":
		unsaved = true
	# Commands arrive on commit (e.g. drag release). Save before the host
	# can replace the graph, without changing its dirty flag or recent files.
	flush()
	if active != "" and (named or op == "open"):
		app.document_name = _title(active)
	if is_open():
		_refresh()

func _title(path: String) -> String:
	return path.get_file().trim_suffix(".json").trim_suffix(".looseleaf")

func _unused_path() -> String:
	var base := _title(app.document_name).validate_filename().strip_edges().left(48)
	if base.is_empty() or base.begins_with("."):
		base = "Untitled"
	var root := ProjectSettings.globalize_path(DRAFTS)
	var path := root.path_join(base + SUFFIX)
	var index := 1
	while FileAccess.file_exists(path) or DirAccess.dir_exists_absolute(path):
		index += 1
		path = root.path_join("%s (%d)%s" % [base, index, SUFFIX])
	return path

func flush() -> void:
	if not local or not unsaved:
		return
	var error := DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(DRAFTS))
	if error != OK:
		app._message("Cannot create local draft folder. Use Save As.", true)
		return
	var path := active if active != "" else _unused_path()
	var problem := str(app.graph.command(JSON.stringify({"op":"save", "path":path})))
	if problem != "":
		app._message("Draft failed · " + problem, true)
		return
	active = path
	unsaved = false

func _switch(target: String) -> void:
	flush()
	if local and unsaved:
		return
	if target == "new":
		pending_name = field.text.strip_edges().validate_filename()
		if pending_name == "":
			pending_name = "Untitled"
		field.clear()
	panel.hide()
	app._replace(target)

func _box(color: Color, radius := 8) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	box.set_content_margin_all(8)
	return box

func _label(parent: Container, caption: String, size: int, color: Color) -> Label:
	var label := Label.new()
	parent.add_child(label)
	label.text = caption
	label.add_theme_color_override("font_color", color)
	label.add_theme_font_size_override("font_size", size)
	label.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	return label

func _button(parent: Container, caption: String, symbol: String, action: Callable, current := false) -> Button:
	var button := Button.new()
	parent.add_child(button)
	button.text = caption
	button.alignment = HORIZONTAL_ALIGNMENT_LEFT
	button.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	button.custom_minimum_size = Vector2(34, 34)
	button.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	if symbol:
		button.icon = app.icon(symbol)
		button.add_theme_constant_override("icon_max_width", 17)
		button.add_theme_constant_override("h_separation", 9)
	button.add_theme_stylebox_override("normal", _box(selected if current else Color.TRANSPARENT))
	button.add_theme_stylebox_override("hover", _box(hover))
	button.add_theme_stylebox_override("pressed", _box(selected))
	for state in ["font_color", "icon_normal_color", "font_focus_color"]:
		button.add_theme_color_override(state, accent if current else ink)
	for state in ["font_hover_color", "icon_hover_color", "font_pressed_color", "icon_pressed_color"]:
		button.add_theme_color_override(state, accent)
	button.pressed.connect(action)
	return button

func open() -> void:
	for child in panel.get_children():
		panel.remove_child(child)
		child.queue_free()
	ink = Color("#eef1f2" if app.dark else "#242a2b")
	subdued = Color("#a7afb9" if app.dark else "#59666b")
	accent = Color("#9be4c3" if app.dark else "#146048")
	selected = Color("#324b43" if app.dark else "#d5efe2")
	hover = Color("#34393f" if app.dark else "#e7edeb")
	var box := _box(Color("#222529" if app.dark else "#fcfcfa"), 14)
	box.set_content_margin_all(12)
	box.set_border_width_all(1)
	box.border_color = Color("#393d43" if app.dark else "#d6dad7")
	box.shadow_size = 8
	box.shadow_color = Color(0, 0, 0, 0.16)
	panel.add_theme_stylebox_override("panel", box)
	var column := VBoxContainer.new()
	panel.add_child(column)
	column.add_theme_constant_override("separation", 6)
	var header := HBoxContainer.new()
	column.add_child(header)
	_label(header, "Workspace", 16, ink)
	_button(header, "×", "", close).tooltip_text = "Close workspace  ·  Esc"
	var create := HBoxContainer.new()
	column.add_child(create)
	field = LineEdit.new()
	create.add_child(field)
	field.placeholder_text = "New canvas name"
	field.max_length = 48
	field.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	field.add_theme_stylebox_override("normal", _box(hover))
	field.add_theme_color_override("font_color", ink)
	field.add_theme_color_override("font_placeholder_color", subdued)
	field.add_theme_color_override("caret_color", accent)
	field.text_submitted.connect(func(_value): _switch("new"))
	_button(create, "", "file-plus", _switch.bind("new"), true).tooltip_text = "Create local canvas"
	_label(column, "LOCAL CANVASES", 11, subdued)
	var scroll := ScrollContainer.new()
	column.add_child(scroll)
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	rows = VBoxContainer.new()
	scroll.add_child(rows)
	rows.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	rows.add_theme_constant_override("separation", 2)
	status = _label(column, "", 12, subdued)
	status.tooltip_text = "Drafts stay on this device. Save As exports a separate graph."
	column.add_child(HSeparator.new())
	_button(column, "Open & examples", "mark", func(): close(); app.desk.home())
	_button(column, "Library", "box", func(): close(); app.library())
	_button(column, "Save as…", "save", func(): close(); app._save())
	_refresh()
	panel.show()

func _refresh() -> void:
	for child in rows.get_children():
		rows.remove_child(child)
		child.queue_free()
	var modified := {}
	if local and DirAccess.dir_exists_absolute(DRAFTS):
		for file in DirAccess.get_files_at(DRAFTS):
			if file.ends_with(SUFFIX):
				var path := ProjectSettings.globalize_path(DRAFTS.path_join(file))
				modified[path] = FileAccess.get_modified_time(path)
	var paths := modified.keys()
	paths.sort_custom(func(a, b): return modified[a] > modified[b])
	if active == "":
		_button(rows, app.document_name, "graph", close, true).tooltip_text = "Current canvas"
	for path in paths:
		var action := close if path == active else _switch.bind("recent:" + path)
		var row := _button(rows, _title(path), "graph", action, path == active)
		row.tooltip_text = _title(path) + "\n" + Time.get_datetime_string_from_unix_time(modified[path], true) + " UTC"
	status.text = "Edits autosave on this device" if active == "" else "Saved locally · " + _title(active)
	if unsaved:
		status.text = "Draft pending · Use Save As"
	if not local:
		status.text = "Local drafts disabled"
