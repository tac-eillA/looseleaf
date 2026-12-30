extends Control

var dark := false
var fg: Color:
	get: return Color("#e5e5e5" if dark else "#2b2b2b")
var surface: Color:
	get: return Color("#242424" if dark else "#ffffff")
var hover: Color:
	get: return Color("#414141" if dark else "#e4e4e4")
var border: Color:
	get: return Color("#484848" if dark else "#d4d4d4")
var MINT: Color:
	get: return Color("#9be4c3" if dark else "#006945")
var MUTED: Color:
	get: return Color("#b0b0b0" if dark else "#595959")

var navigation = preload("res://navigation.gd").new()
var media = preload("res://media.gd").new()
var automation = preload("res://automation.gd").new()
var settings = preload("res://settings.gd").new()
var chat_panel = preload("res://chat.gd").new()
var sidebar = preload("res://workspace.gd").new()
var inspector = preload("res://inspector.gd").new()
var results = preload("res://results.gd").new()
var library_panel = preload("res://library.gd").new()
var bars: Array[PanelContainer] = []
var popup := PopupMenu.new()
var callbacks: Array[Callable] = []
var title_button: Button
var focused := false
var capturing := false
var png := FileDialog.new()
var captured: Image
var cards_by_id := {}
const INK := [0x252525, 0x168fc1, 0xf59f21, 0x158761, 0xd74d44]
const HINTS := {
	"capture": "Drag a region to save as PNG",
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
var status := Label.new()
var zoom_label: Label
var tools := {}
var tool := "select"
var pen_options: HBoxContainer
var erase_options: HBoxContainer
var fit_button: Button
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
	get_window().min_size = Vector2i(800, 540)
	OS.low_processor_usage_mode = true
	theme = Theme.new()
	theme.default_font_size = 14
	_apply_theme()
	add_child(canvas)
	canvas.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	canvas.ink_color = INK[0]
	canvas.ink_width = 4.0
	canvas.capture_requested.connect(_capture_region)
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
	for controller in [sidebar, inspector, chat_panel, library_panel, results, navigation, media, automation]:
		add_child(controller)
		controller.setup(self)
	canvas.navigation = navigation
	add_child(popup)
	popup.add_theme_constant_override("v_separation", 10)
	popup.add_theme_constant_override("icon_max_width", 17)
	popup.id_pressed.connect(func(id): callbacks[id].call())
	add_child(status)
	status.set_anchors_and_offsets_preset(PRESET_BOTTOM_WIDE)
	status.offset_left = 145
	status.offset_right = -145
	status.offset_top = -102
	status.offset_bottom = -73
	status.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	status.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	status.mouse_filter = MOUSE_FILTER_IGNORE
	status.add_theme_stylebox_override("normal", _style(Color(0.11,0.11,0.11,0.94)))
	status.add_theme_font_size_override("font_size", 13)
	status.hide()
	add_child(toast)
	toast.one_shot = true
	toast.timeout.connect(_hint)
	_choose("select")
	_apply({"op": "demo"})
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--starter="):
			_proceed("example:" + arg.trim_prefix("--starter="))
	add_child(settings)
	settings.setup(self)
	canvas.fit.call_deferred()
	if "--live" in OS.get_cmdline_user_args():
		_watch_canvas()

func _style(color: Color, radius := 9) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	box.set_content_margin_all(7)
	return box

func icon(key: String) -> Texture2D:
	if key in ["undo", "redo", "hand"]:
		return load("res://%s.svg" % key)
	var shapes := {
		"sidebar":"M4 4H20V20H4Z M10 4V20",
		"inspector":"M4 4H20V20H4Z M14 4V20",
		"down":"M8 10L12 14L16 10",
		"more":"M5 12h.5 M12 12h.5 M19 12h.5",
		"plus":"M5 12H19 M12 5V19",
		"minus":"M5 12H19",
		"eye":"M2 12Q12 -2 22 12Q12 26 2 12Z M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0",
	}
	if not key in shapes:
		return load("res://icons/%s.svg" % key)
	var img := Image.new()
	img.load_svg_from_string('<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="%s" fill="none" stroke="white" stroke-width="%s" stroke-linecap="round" stroke-linejoin="round"/></svg>' % [shapes[key], "3" if key == "more" else "1.8"], 2)
	return ImageTexture.create_from_image(img)

func _bar(anchor: int, offset: Vector2, compact := false) -> HBoxContainer:
	var panel := PanelContainer.new()
	bars.append(panel)
	add_child(panel)
	var box := _style(surface, 12)
	box.set_content_margin_all(5)
	box.set_border_width_all(1)
	box.border_color = border
	box.shadow_size = 9
	box.shadow_offset = Vector2(0, 3)
	box.shadow_color = Color(0, 0, 0, 0.085)
	panel.add_theme_stylebox_override("panel", box)
	panel.set_anchors_and_offsets_preset(anchor, PRESET_MODE_MINSIZE)
	if anchor not in [PRESET_TOP_LEFT, PRESET_BOTTOM_LEFT]:
		panel.grow_horizontal = GROW_DIRECTION_BOTH if anchor in [PRESET_CENTER_BOTTOM, PRESET_CENTER_TOP] else GROW_DIRECTION_BEGIN
	if anchor in [PRESET_BOTTOM_RIGHT, PRESET_CENTER_BOTTOM, PRESET_BOTTOM_LEFT]:
		panel.grow_vertical = GROW_DIRECTION_BEGIN
	panel.position += offset
	var row := HBoxContainer.new()
	row.set_meta("compact", compact)
	row.add_theme_constant_override("separation", 2)
	panel.add_child(row)
	return row

func _button(row: Container, caption: String, tip: String, action: Callable, icon_name := "") -> Button:
	var b := Button.new()
	b.text = caption
	b.tooltip_text = tip
	b.focus_mode = FOCUS_NONE
	b.mouse_default_cursor_shape = CURSOR_POINTING_HAND
	var compact: bool = row.get_meta("compact", false)
	b.custom_minimum_size = Vector2(28,28) if compact else Vector2(36,36)
	if icon_name:
		b.icon = icon(icon_name)
		b.add_theme_constant_override("icon_max_width", 16 if compact else 19)
		b.add_theme_constant_override("h_separation", 7)
	for state in ["normal","hover","pressed","focus"]:
		var bg := _style(Color.TRANSPARENT if state == "normal" else hover, 8)
		bg.set_content_margin_all(4 if compact else 6)
		b.add_theme_stylebox_override(state, bg)
		b.add_theme_color_override("icon_" + state + "_color", fg)
	b.add_theme_color_override("font_color", fg)
	b.add_theme_color_override("font_hover_color", fg)
	b.add_theme_color_override("font_pressed_color", fg)
	b.pressed.connect(action)
	row.add_child(b)
	return b

func _apply_theme() -> void:
	for type in ["Label", "LineEdit", "TextEdit", "Button", "OptionButton", "PopupMenu", "CheckBox"]:
		for key in ["font_color", "font_hover_color", "font_focus_color", "font_pressed_color", "font_readonly_color", "caret_color"]:
			theme.set_color(key, type, fg)
		theme.set_color("font_placeholder_color", type, MUTED)
		theme.set_color("selection_color", type, Color("#659ee070"))
		if type == "Label":
			continue
		for state in ["normal", "read_only", "hover", "pressed", "focus"]:
			var box := _style(surface if state == "normal" else hover, 7)
			box.set_border_width_all(1)
			box.border_color = border
			theme.set_stylebox(state, type, box)
	for type in ["AcceptDialog","PopupMenu","PopupPanel"]:
		var panel := _style(surface, 9)
		panel.set_content_margin_all(12)
		panel.border_color = border
		panel.set_border_width_all(1)
		theme.set_stylebox("panel", type, panel)
	var cross := Image.new()
	cross.load_svg_from_string('<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path d="M4 4L12 12M12 4L4 12" fill="none" stroke="#%s" stroke-width="1.6"/></svg>' % fg.to_html(false))
	for key in ["close", "close_pressed"]:
		theme.set_icon(key, "Window", ImageTexture.create_from_image(cross))
	theme.set_color("title_color", "Window", fg)
	var frame := _style(surface, 9)
	frame.set_expand_margin_all(6)
	frame.expand_margin_top = 32
	frame.shadow_size = 18
	frame.shadow_color = Color(0,0,0,0.15)
	theme.set_stylebox("embedded_border", "Window", frame)
	theme.set_stylebox("embedded_unfocused_border", "Window", frame)

func _header() -> void:
	var row := _bar(PRESET_TOP_LEFT, Vector2(16, 16))
	_button(row, "", "Workspace sidebar", workspace, "sidebar")
	title_button = _button(row, "Workspace", "Canvases and examples", desk.home, "mark")
	title_button.add_theme_constant_override("icon_max_width", 21)
	_button(row, "", "File options", _file_menu, "down").custom_minimum_size.x = 26
	var actions := _bar(PRESET_TOP_RIGHT, Vector2(-16, 16))
	_button(actions, "", "Chat", chat, "chat")
	_button(actions, "", "More  ·  Ctrl/Cmd K", _more_menu, "more")

func _toolbar() -> void:
	var row := _bar(PRESET_CENTER_TOP, Vector2(0, 16))
	for item in [["select","Select  ·  V","select"], ["ink","Draw  ·  B","pen"],
			["erase","Erase  ·  E","eraser"], ["capture","Capture canvas region  ·  R","capture"]]:
		tools[item[0]] = _button(row, "", item[1], _choose.bind(item[0]), item[2])
	row.add_child(VSeparator.new())
	_button(row, "", "Add to canvas", _add_menu, "plus")
	pen_options = _bar(PRESET_CENTER_TOP, Vector2(0,72), true)
	for color in INK:
		var swatch := _button(pen_options, "●", "Pen colour", _set_color.bind(color))
		swatch.add_theme_font_size_override("font_size", 19)
		swatch.add_theme_color_override("font_color", Color.hex((color << 8) | 255))
	for w in [2,4,8]:
		_button(pen_options, str(w), "Stroke width", func(): canvas.ink_width = w)
	erase_options = _bar(PRESET_CENTER_TOP, Vector2(0,72), true)
	_button(erase_options, "Whole stroke", "Remove entire strokes", navigation.set_segment.bind(false))
	_button(erase_options, "Segment", "Trim the ink under the eraser", navigation.set_segment.bind(true))
	erase_options.add_child(VSeparator.new())
	_button(erase_options, "Clear ink…", "Review before clearing all ink", navigation.clear_ink)
	var history := _bar(PRESET_BOTTOM_LEFT, Vector2(16, -16), true)
	_button(history, "", "Undo  ·  Ctrl/Cmd Z", func(): _apply({"op":"undo"}), "undo")
	_button(history, "", "Redo  ·  Ctrl/Cmd Shift Z", func(): _apply({"op":"redo"}), "redo")
	var center := _bar(PRESET_CENTER_BOTTOM, Vector2(0,-16))
	run_button = _button(center, "Run canvas", "Run  ·  Ctrl/Cmd Enter", run_canvas, "play")
	run_button.add_theme_font_size_override("font_size",13)
	run_button.add_theme_constant_override("icon_max_width",16)
	run_button.add_theme_stylebox_override("normal", _style(Color("#324b43" if dark else "#e3f2ec")))
	run_button.add_theme_color_override("font_color", MINT)
	run_button.add_theme_color_override("icon_normal_color", MINT)
	var zoom := _bar(PRESET_BOTTOM_RIGHT, Vector2(-16, -16), true)
	_button(zoom, "", "Zoom out", canvas.zoom_by.bind(0.8), "minus")
	zoom_label = Label.new()
	zoom_label.custom_minimum_size.x = 42
	zoom_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	zoom_label.add_theme_color_override("font_color", fg)
	zoom_label.add_theme_font_size_override("font_size",13)
	zoom.add_child(zoom_label)
	_button(zoom, "", "Zoom in", canvas.zoom_by.bind(1.25), "plus")
	fit_button = _button(zoom, "", "Fit canvas", canvas.fit, "fit")
	refresh_shortcuts()
	zoom.add_child(VSeparator.new())
	_button(zoom, "", "Inspector", inspect_panel, "inspector")
	_button(zoom, "", "Focus mode  ·  Escape to return", _focus_mode, "eye")
	_choose(tool)

func refresh_shortcuts() -> void:
	for key in tools:
		var title: String = tools[key].tooltip_text.get_slice("  ·  ", 0)
		tools[key].tooltip_text = title + "  ·  " + settings.hint(title)
	fit_button.tooltip_text = "Fit canvas  ·  " + settings.hint("Fit canvas")

func _choose(name_of_tool: String) -> void:
	tool = name_of_tool
	canvas.set_tool(tool)
	pen_options.get_parent().visible = not focused and tool == "ink"
	erase_options.get_parent().visible = not focused and tool == "erase"
	for i in 2:
		var active: bool = bool(i) == navigation.segment
		erase_options.get_child(i).add_theme_stylebox_override("normal", _style(hover if active else Color.TRANSPARENT, 8))
	for key in tools:
		var b: Button = tools[key]
		b.add_theme_stylebox_override("normal", _style(hover if key == tool else Color.TRANSPARENT,8))
	_hint()
	if tool in ["pan","connect","capture"]:
		_message(HINTS[tool])

func _hint() -> void:
	status.hide()

func _set_color(value: int) -> void:
	canvas.ink_color = value

func _message(text: String, error := false) -> void:
	if settings.is_inside_tree():
		settings.record(text, error)
	status.text = text
	status.show()
	status.add_theme_color_override("font_color", Color("#ffb8ab") if error else Color.WHITE)
	toast.start(5.0 if error else 2.5)

func _menu(at: Vector2, entries: Array) -> void:
	popup.clear()
	callbacks.clear()
	for entry in entries:
		if entry.is_empty():
			popup.add_separator()
		else:
			if entry.size() > 2:
				popup.add_icon_item(icon(entry[2]), entry[0], callbacks.size())
				popup.set_item_icon_modulate(popup.item_count - 1,fg)
			else:
				popup.add_item(entry[0], callbacks.size())
			callbacks.append(entry[1])
	popup.min_size = Vector2i(192, 0)
	popup.reset_size()
	popup.popup(Rect2i(Vector2i(at),Vector2i(192,0)))

func _file_menu() -> void:
	_menu(Vector2(16,70), [["Canvases and examples",desk.home],["New canvas",_replace.bind("new")],["Open…",_replace.bind("open")],["Save as…",_save],["Canvas outline",outline]])

func _add_menu() -> void:
	_menu(Vector2(size.x/2-96,70), [
		["Function",desk._place.bind("templates","basic-function"),"code"],
		["System",desk._place.bind("templates","basic-system"),"box"],
		["Note",_edit.bind({}),"note"],[],["Library",library,"graph"]])

func _arrange() -> void:
	if _apply({"op":"arrange"}):
		canvas.fit()

# Keep these entry points discoverable even without a keyboard.
func _more_menu() -> void:
	_menu(Vector2(size.x - 246,70), [
		["Commands    Ctrl/Cmd K", commands.palette, "keyboard"],
		["Canvas editing", commands.section.bind("Edit"), "select"],
		["Navigation and ink", commands.section.bind("View"), "pen"],
		["Inspector", inspect_panel, "graph"],
		["Compile brief", brief, "note"],
		["Last results", desk.show_last, "play"], [],
		["Project tools", commands.section.bind("Project"), "box"],
		["Agent and Git", commands.section.bind("Agent"), "chat"],
		["Voice and capture", _panel.bind(media), "mic"],
		["Automation", _panel.bind(automation), "refresh"], [],
		["Settings", _panel.bind(settings), "keyboard"],
		["Help    F1", settings.help, "sparkles"],
		["Save as…", _save, "save"]])

func _focus_mode() -> void:
	focused = not focused
	canvas.queue_redraw()
	_close_panels()
	for bar in bars:
		bar.visible = not focused
	if not focused:
		_choose(tool)
	else:
		_message("Press Escape to restore controls")

func _close_panels() -> void:
	for panel in [sidebar, inspector, chat_panel, media, automation, settings]:
		if panel.is_inside_tree() and panel.is_open():
			panel.close()

func _panel(panel) -> void:
	var was_open: bool = panel.is_open()
	_close_panels()
	if not was_open:
		panel.open()

func workspace() -> void:
	_panel(sidebar)

func inspect_panel() -> void:
	_panel(inspector)

func chat() -> void:
	_panel(chat_panel)

func capture() -> void:
	_choose("capture")

func _capture_region(rect: Rect2) -> void:
	capturing = true
	_close_panels()
	for bar in bars:
		bar.hide()
	_hint()
	await RenderingServer.frame_post_draw
	var image := get_viewport().get_texture().get_image()
	capturing = false
	for bar in bars:
		bar.visible = not focused
	_choose("select")
	var area := Rect2i(rect.abs()).intersection(Rect2i(Vector2i.ZERO,image.get_size()))
	if area.has_area():
		captured = image.get_region(area)
		png.current_file = "Canvas capture.png"
		png.popup_centered_ratio(0.7)

func toggle_theme() -> void:
	dark = not dark
	_apply_theme()
	# A color change must not cancel an active recording or provider run.
	if chat_panel.is_open():
		chat_panel._colors()
	var old_zoom := zoom_label.text
	for bar in bars:
		remove_child(bar)
		bar.queue_free()
	bars.clear()
	_header()
	_toolbar()
	zoom_label.text = old_zoom
	if focused:
		for bar in bars:
			bar.hide()
	canvas.set_dark(dark)
	_update_title()
	settings.theme_changed()

func _update_title() -> void:
	get_window().title = document_name + (" •" if dirty else "") + " — Looseleaf"
	title_button.tooltip_text = document_name + ("  ·  Unsaved" if dirty else "")
	run_button.text = "Running…" if desk.running else ("Fetch & run" if graph.needs_live() else "Run canvas")
	run_button.disabled = desk.running

# Graph::move_nodes changes only positions. After Rust accepts the transaction,
# update the same card dictionaries shared by the canvas, inspector and outline.
func _move_view(command: Dictionary) -> void:
	var positions: Array
	if command.op == "move":
		positions = [[command.id, command.x, command.y]]
	else:
		positions = command.positions
	for move in positions:
		var card: Dictionary = cards_by_id[move[0]]
		var point := Vector2(move[1], move[2])
		card.x = point.x
		card.y = point.y

func _apply(command: Dictionary) -> bool:
	var error := str(graph.command(JSON.stringify(command, "", true, true)))
	if error:
		_message(error, true)
		return false
	var op: String = command.op
	if op == "copy":
		return true
	if op != "save":
		if op in ["move", "move_selection"]:
			_move_view(command)
			desk.changed(desk.data)
		else:
			var data: Dictionary = JSON.parse_string(graph.snapshot())
			cards_by_id.clear()
			for card in data.nodes:
				cards_by_id[card.id] = card
			canvas.set_graph(data)
			desk.changed(data)
		canvas.set_results({})
		inspector.changed(op in ["open","demo","new"])
		if op in ["add", "duplicate", "template", "create_function"]:
			canvas.select_node(desk.data.nodes.back().id)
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
	sidebar.changed(op)
	navigation.changed(op)
	for controller in [automation, media, settings]:
		if controller.is_inside_tree() and controller.has_method("changed"):
			controller.changed(op)
	_update_title()
	return true

func library() -> void:
	_close_panels()
	library_panel.open()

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
	add_child(png)
	png.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	png.access = FileDialog.ACCESS_FILESYSTEM
	png.filters = PackedStringArray(["*.png ; Canvas capture"])
	png.file_selected.connect(func(path):
		var failed := captured.save_png(path) != OK
		_message("Could not save PNG" if failed else "Saved " + path.get_file(), failed)
		captured = null)
	png.canceled.connect(func(): captured = null)
	add_child(files)
	files.access = FileDialog.ACCESS_FILESYSTEM
	files.filters = PackedStringArray(["*.json ; Looseleaf graph"])
	files.file_selected.connect(func(path):
		_apply({"op": "save" if files.file_mode == FileDialog.FILE_MODE_SAVE_FILE else "open", "path": path}))
	add_child(confirm)
	confirm.dialog_text = "Leave this canvas without exporting your changes?"
	confirm.ok_button_text = "Continue"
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
	sidebar.flush()
	if dirty and (sidebar.unsaved or sidebar.active.is_empty()):
		for connection in confirm.confirmed.get_connections():
			confirm.confirmed.disconnect(connection.callable)
		confirm.confirmed.connect(_proceed.bind(op), CONNECT_ONE_SHOT)
		confirm.popup_centered()
	else:
		_proceed(op)

func _proceed(op: String) -> void:
	match op:
		"quit":
			sidebar.flush()
			get_tree().quit()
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
	if commands.is_open() or library_panel.is_open() or results.is_open() or event.echo:
		return
	var focus := get_viewport().gui_get_focus_owner()
	if (focus is LineEdit or focus is TextEdit) and event.keycode != KEY_ESCAPE:
		return
	if not (settings.is_open() or automation.is_open() or media.is_open()) and event.pressed and event.keycode == KEY_H and not event.is_command_or_control_pressed() and canvas.handle_key(event):
		get_viewport().set_input_as_handled()
		return
	if event.pressed and settings.handle_key(event):
		get_viewport().set_input_as_handled()
		return
	if (media.is_open() and media.handle_key(event)) or (automation.is_open() and automation.handle_key(event)):
		get_viewport().set_input_as_handled()
		return
	if settings.is_open() or automation.is_open() or media.is_open():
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
	for controller in [sidebar, chat_panel, navigation, canvas]:
		if controller.has_method("handle_key") and controller.handle_key(event):
			get_viewport().set_input_as_handled()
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
			KEY_ESCAPE:
				if focused:
					_focus_mode()
				else:
					_choose("select")
			KEY_R: capture()
			KEY_L: library()
			KEY_V: _choose("select")
			KEY_B: _choose("ink")
			KEY_C: _choose("connect")
			KEY_E: _choose("erase")
			KEY_H: _choose("pan")
			KEY_N: _edit({})
			KEY_F, KEY_0: canvas.fit()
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
