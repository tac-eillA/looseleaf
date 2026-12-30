extends Node

# Only drafts in this directory are autosave targets. Opening a regular graph
# starts a fresh draft on the first edit, even if its filename matches one here.
const DRAFTS := "user://godot-drafts"
const SUFFIX := ".looseleaf.json"

const HISTORY := DRAFTS + "/history"
const LIMIT := 256 * 1024 * 1024
const MAX_CANVASES := 1024

var move_save := Timer.new()
var page := "Canvases"
var search: LineEdit
var picker := FileDialog.new()
var preview := ConfirmationDialog.new()
var staged: Array = []
var fingerprint := ""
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
	add_child(move_save)
	move_save.one_shot = true
	move_save.timeout.connect(_finish_move)
	add_child(panel)
	panel.hide()
	panel.set_anchors_and_offsets_preset(Control.PRESET_LEFT_WIDE)
	panel.offset_left = 18
	panel.offset_right = 342
	panel.offset_top = 80
	panel.offset_bottom = -92
	app.confirm.canceled.connect(func(): pending_name = "")
	add_child(picker)
	picker.access = FileDialog.ACCESS_FILESYSTEM
	picker.filters = PackedStringArray(["*.json ; Looseleaf project or graph"])
	picker.file_selected.connect(_selected_file)
	add_child(preview)
	preview.title = "Import canvases"
	preview.ok_button_text = "Add copies"
	preview.confirmed.connect(_add_copies)
	preview.canceled.connect(func(): staged.clear())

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
		fingerprint = ""
		unsaved = false
		if op == "open" and local and not app.desk.recent.is_empty():
			var path: String = app.desk.recent[0]
			if path.get_base_dir() == ProjectSettings.globalize_path(DRAFTS) and path.ends_with(SUFFIX) and not _linked(path):
				active = path
				fingerprint = FileAccess.get_sha256(path)
		elif named:
			app.document_name = pending_name
			unsaved = true
		pending_name = ""
	elif op != "save":
		unsaved = true
	if local and op in ["move", "move_selection"]:
		move_save.start(0.4)
		return
	flush()
	if active != "" and (named or op == "open"):
		app.document_name = _title(active)
	if is_open():
		_refresh()

func _title(path: String) -> String:
	return path.get_file().trim_suffix(".json").trim_suffix(".looseleaf")

func _linked(path: String) -> bool:
	var parent := DirAccess.open(path.get_base_dir())
	return parent != null and parent.is_link(path.get_file())

func _occupied(path: String) -> bool:
	return FileAccess.file_exists(path) or DirAccess.dir_exists_absolute(path) or _linked(path)

func _unused_path(title: String) -> String:
	var base := title.validate_filename().strip_edges().left(64)
	if base.is_empty() or base.begins_with("."):
		base = "Untitled"
	var root := ProjectSettings.globalize_path(DRAFTS)
	var path := root.path_join(base + SUFFIX)
	var index := 1
	while _occupied(path):
		index += 1
		path = root.path_join("%s (%d)%s" % [base, index, SUFFIX])
	return path

func _ensure_folder(folder: String) -> bool:
	var root := ProjectSettings.globalize_path(DRAFTS)
	if _linked(root) or _linked(ProjectSettings.globalize_path(folder)):
		return false
	return DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(folder)) == OK

func flush() -> void:
	move_save.stop()
	if not local or not unsaved:
		return
	if not _ensure_folder(DRAFTS):
		app._message("Cannot create local draft folder. Use Save As.", true)
		return
	var path := active
	var conflict := path != "" and (
		_linked(path) or not FileAccess.file_exists(path)
		or fingerprint == "" or FileAccess.get_sha256(path) != fingerprint
	)
	if path == "" or conflict:
		path = _unused_path(_title(app.document_name) if active == "" else _title(active))
	elif not _roll(path):
		app._message("Could not back up the previous draft. Saving a separate copy.", true)
		path = _unused_path(_title(active))
	var problem := str(app.graph.command(JSON.stringify({"op":"save", "path":path})))
	if problem != "":
		app._message("Draft failed · " + problem, true)
		return
	active = path
	fingerprint = FileAccess.get_sha256(path)
	unsaved = false
	if conflict:
		app.document_name = _title(path)
		app._message("Draft changed outside Looseleaf. Saved as " + _title(path), true)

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
	var tabs := HBoxContainer.new()
	column.add_child(tabs)
	for title in ["Canvases", "Recovery", "Transfer"]:
		_button(tabs, title, "", _show_page.bind(title), page == title).size_flags_horizontal = Control.SIZE_EXPAND_FILL
	if page == "Canvases":
		var create := HBoxContainer.new()
		column.add_child(create)
		field = _entry(create, "New canvas name")
		field.max_length = 48
		field.text_submitted.connect(func(_value): _switch("new"))
		_button(create, "", "file-plus", _switch.bind("new"), true).tooltip_text = "Create local canvas"
		search = _entry(column, "Search canvases · Enter for cards")
		search.text_changed.connect(func(_value): _refresh())
		search.text_submitted.connect(func(_value): _refresh(true))
	elif page == "Recovery":
		_button(column, "Take snapshot", "history", _snapshot, true)
		_label(column, "Open a recovery point as a new copy.", 12, subdued)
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
	var footer := HBoxContainer.new()
	column.add_child(footer)
	for item in [["Home", "home", _home], ["Library", "box", _library], ["Save as…", "save", _export_graph]]:
		var button := _button(footer, item[0], item[1], item[2])
		button.add_theme_font_size_override("font_size", 13)
		button.add_theme_constant_override("h_separation", 5)
		button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_refresh()
	panel.show()

func _home() -> void:
	close()
	app.desk.home()

func _library() -> void:
	close()
	app.library()

func _export_graph() -> void:
	close()
	app._save()

func _entry(parent: Container, hint: String) -> LineEdit:
	var entry := LineEdit.new()
	parent.add_child(entry)
	entry.placeholder_text = hint
	entry.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	entry.add_theme_stylebox_override("normal", _box(hover))
	entry.add_theme_color_override("font_color", ink)
	entry.add_theme_color_override("font_placeholder_color", subdued)
	entry.add_theme_color_override("caret_color", accent)
	return entry

func _show_page(title: String) -> void:
	page = title
	if not is_open():
		app.workspace()
	else:
		open()
	if title == "Canvases":
		search.grab_focus()

func actions() -> Array:
	return [
		["Search projects and cards", _show_page.bind("Canvases")],
		["Version history and recovery", _show_page.bind("Recovery")],
		["Take canvas snapshot", _snapshot],
		["Export project backup…", _pick.bind(true)],
		["Import project or canvas…", _pick.bind(false)],
	]

func _files(folder: String) -> Array:
	var modified := {}
	var root := ProjectSettings.globalize_path(folder)
	if local and DirAccess.dir_exists_absolute(root) and not _linked(root) and not _linked(ProjectSettings.globalize_path(DRAFTS)):
		for file in DirAccess.get_files_at(root):
			var path := root.path_join(file)
			if file.ends_with(SUFFIX) and not _linked(path):
				modified[path] = FileAccess.get_modified_time(path)
	var paths := modified.keys()
	paths.sort_custom(func(a, b): return a > b if modified[a] == modified[b] else modified[a] > modified[b])
	return paths

func _matches_card(path: String, query: String) -> bool:
	var graph = app.graph
	if path != "":
		graph = LooseleafGraph.new()
		if str(graph.command(JSON.stringify({"op":"open", "path":path}))) != "":
			return false
	for node in JSON.parse_string(graph.snapshot()).nodes:
		if node.title.findn(query) >= 0 or node.body.findn(query) >= 0:
			return true
	return false

func _refresh(cards := false) -> void:
	for child in rows.get_children():
		rows.remove_child(child)
		child.queue_free()
	if page == "Recovery":
		_history()
		return
	if page == "Transfer":
		_label(rows, "PROJECT BACKUP", 11, subdued)
		_note("Export all local canvases and the current canvas, including images and inputs. History stays here.")
		_button(rows, "Export backup…", "download", _pick.bind(true), true)
		rows.add_child(HSeparator.new())
		_note("Preview a project backup or a single graph, then add copies to this device.")
		_button(rows, "Import copies…", "file-plus", _pick.bind(false))
		status.text = "Existing canvases are kept"
		return
	var query := search.text.strip_edges()
	var paths := _files(DRAFTS)
	if active == "" or not paths.has(active):
		paths.push_front(active)
	for path in paths:
		var title: String = _title(path) if path != "" else app.document_name
		if title.findn(query) < 0 and query != "" and not (cards and _matches_card(path, query)):
			continue
		var action := close if path == active else _switch.bind("recent:" + path)
		var row := _button(rows, title, "graph", action, path == active)
		row.tooltip_text = title + (" · Current canvas" if path == active else "\n" + _date(path))
	status.text = "Edits autosave on this device" if active == "" else "Saved locally · " + _title(active)
	if query != "":
		status.text = "%d matches" % rows.get_child_count() + ("" if cards else " · Enter to include cards")
	if unsaved:
		status.text = "Draft pending · Use Save As"
	if not local:
		status.text = "Local drafts disabled"

func _note(caption: String) -> void:
	var line := _label(rows, caption, 13, subdued)
	line.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	line.text_overrun_behavior = TextServer.OVERRUN_NO_TRIMMING

func _date(path: String) -> String:
	return Time.get_datetime_string_from_unix_time(FileAccess.get_modified_time(path), true) + " UTC"

func _finish_move() -> void:
	flush()
	if is_open():
		_refresh()

func _point(kind: String, title: String) -> String:
	var stamp := int(Time.get_unix_time_from_system() * 1000000)
	var name := "%s-%d-%08x-%s%s" % [kind, stamp, randi(), title.validate_filename().left(64), SUFFIX]
	return ProjectSettings.globalize_path(HISTORY).path_join(name)

func _roll(path: String) -> bool:
	if not _ensure_folder(HISTORY):
		return false
	var point := _point("auto", _title(path))
	if _occupied(point):
		return false
	if DirAccess.copy_absolute(path, point) != OK or FileAccess.get_sha256(point) != fingerprint:
		DirAccess.remove_absolute(point)
		return false
	var count := 0
	var size := 0
	for previous in _files(HISTORY):
		if not _automatic(previous):
			continue
		var file := FileAccess.open(previous, FileAccess.READ)
		if file == null:
			continue
		size += file.get_length()
		file.close()
		count += 1
		if count > 10 or size > LIMIT:
			DirAccess.remove_absolute(previous)
	return true

func _automatic(path: String) -> bool:
	var parts := path.get_file().split("-", true, 3)
	return (
		parts.size() == 4 and parts[0] == "auto"
		and parts[1].length() == 16 and parts[1].is_valid_int()
		and parts[2].length() == 8 and parts[2].is_valid_hex_number()
	)

func _snapshot() -> void:
	flush()
	if not local or not _ensure_folder(HISTORY):
		app._message("Local snapshots unavailable", true)
		return
	var title := _title(active if active != "" else app.document_name)
	var path := _point("snapshot", title)
	if _occupied(path) or str(app.graph.command(JSON.stringify({"op":"save", "path":path}))) != "":
		app._message("Could not save snapshot", true)
		return
	_show_page("Recovery")
	app._message("Snapshot saved · " + title)

func _history() -> void:
	var points := _files(HISTORY)
	for path in points:
		var parts := _title(path).split("-", true, 3)
		if parts.size() != 4:
			continue
		var kind := "Auto" if _automatic(path) else "Snapshot"
		var row := _button(rows, parts[3], "history", _recover.bind(path, parts[3]))
		row.tooltip_text = "Recover a copy of " + parts[3]
		_label(rows, kind + " · " + _date(path), 12, subdued)
	if points.is_empty():
		_note("Take a snapshot before a big change. Earlier drafts also appear here as you edit.")
	status.text = "Up to 10 autosaves · Snapshots kept separately"

func _recover(path: String, title: String) -> void:
	flush()
	if unsaved or not local or not _ensure_folder(DRAFTS) or _linked(path):
		return
	var graph := LooseleafGraph.new()
	var copy := _unused_path("Recovered " + title)
	if _command(graph, "open", path) and _command(graph, "save", copy):
		_switch("recent:" + copy)

func _command(graph, op: String, path: String) -> bool:
	var error := str(graph.command(JSON.stringify({"op":op, "path":path})))
	if error != "":
		app._message(error, true)
		return false
	return true

func _pick(exporting: bool) -> void:
	if not local:
		app._message("Local projects disabled", true)
		return
	flush()
	picker.file_mode = FileDialog.FILE_MODE_SAVE_FILE if exporting else FileDialog.FILE_MODE_OPEN_FILE
	picker.title = "Export all canvases to a new file" if exporting else "Import project or graph"
	picker.current_file = "Looseleaf project.json" if exporting else ""
	picker.popup_centered_ratio(0.75)

func _selected_file(path: String) -> void:
	if picker.file_mode == FileDialog.FILE_MODE_SAVE_FILE:
		_backup(path)
	elif _stage(path):
		var summary := PackedStringArray()
		for sheet in staged.slice(0, 8):
			summary.append(sheet.title.left(48))
		if staged.size() > 8:
			summary.append("… and %d more" % (staged.size() - 8))
		preview.dialog_text = "Add %d local copies? Existing canvases stay intact.\n\n" % staged.size() + "\n".join(summary)
		preview.popup_centered()

# Use the full graph serializer, never the reduced canvas view. The archive
# matches crates/storage/src/canvases/projects.rs (Transfer v1).
func _backup(path: String) -> void:
	flush()
	if not local or unsaved:
		return
	if _occupied(path):
		app._message("Choose a new filename to keep the existing backup.", true)
		return
	var paths := _files(DRAFTS)
	if not paths.has(active):
		paths.push_front(active)
	if paths.size() > MAX_CANVASES:
		app._message("More than 1024 canvases. Use Save As for individual graphs.", true)
		return
	var temp := path + ".%08x.tmp" % randi()
	if _occupied(temp):
		return
	var output := FileAccess.open(temp, FileAccess.WRITE)
	if output == null:
		app._message("Cannot create backup here", true)
		return
	var success := _write_archive(output, paths)
	output.close()
	if not success or _occupied(path) or DirAccess.rename_absolute(temp, path) != OK:
		DirAccess.remove_absolute(temp)
		app._message("Backup failed. Check draft validity, disk space and the 256 MiB limit.", true)
		return
	app._message("Exported %d canvases · %s" % [paths.size(), path.get_file()])

func _write_archive(output: FileAccess, paths: Array) -> bool:
	if not output.store_string('{"looseleaf_project":1,"canvases":['):
		return false
	for index in paths.size():
		var path: String = paths[index]
		var title := _title(path) if path != "" else _title(app.document_name)
		var graph = app.graph
		if path != active:
			graph = LooseleafGraph.new()
			if not _command(graph, "open", path):
				return false
		var temp := FileAccess.create_temp(FileAccess.WRITE, "looseleaf", "json", true)
		if temp == null:
			return false
		var source := temp.get_path_absolute()
		temp.close()
		if not _command(graph, "save", source):
			DirAccess.remove_absolute(source)
			return false
		var bytes := FileAccess.get_file_as_bytes(source)
		DirAccess.remove_absolute(source)
		if bytes.is_empty():
			return false
		title = title.strip_edges().left(80).strip_edges()
		if not _valid_title(title):
			title = "Untitled"
		var header := ("," if index else "") + '{"name":' + JSON.stringify(title) + ',"graph":'
		if not output.store_string(header) or output.get_position() + bytes.size() + 3 > LIMIT:
			return false
		if not output.store_buffer(bytes) or not output.store_string("}"):
			return false
	return output.store_string("]}")

# JSON.parse uses floats even for schema versions, image sizes and ink
# colours. Restore integral values before passing the graph to Rust.
func _numbers(value: Variant) -> Variant:
	if value is float and value == floor(value) and abs(value) < 9007199254740992.0:
		return int(value)
	if value is Dictionary or value is Array:
		for key in value.keys() if value is Dictionary else value.size():
			value[key] = _numbers(value[key])
	return value

func _valid_title(title: String) -> bool:
	if title in ["", ".", ".."] or title.strip_edges() != title or title.length() > 80:
		return false
	for c in title:
		var code := c.unicode_at(0)
		if c == "/" or code == 92 or code < 32 or (code >= 127 and code <= 159):
			return false
	return true

func _stage(path: String) -> bool:
	staged.clear()
	if not local or _linked(path):
		app._message("Choose a local file, not a symbolic link.", true)
		return false
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null or file.get_length() > LIMIT:
		app._message("Cannot read this backup or it exceeds 256 MiB.", true)
		return false
	var doc = JSON.parse_string(file.get_as_text())
	file.close()
	if not doc is Dictionary:
		app._message("Invalid project JSON", true)
		return false
	if not doc.has("canvases"):
		var graph := LooseleafGraph.new()
		if not _command(graph, "open", path):
			return false
		staged.append({"title":_title(path), "graph":graph})
		return true
	var version = doc.get("looseleaf_project", doc.get("aero_project"))
	if (
		doc.size() != 2 or not version is float or version != 1
		or not doc.canvases is Array or doc.canvases.is_empty()
		or doc.canvases.size() > MAX_CANVASES
	):
		app._message("Unsupported project backup", true)
		return false
	var validated := []
	for sheet in doc.canvases:
		if (
			not sheet is Dictionary or sheet.size() != 2
			or not sheet.get("name") is String or not _valid_title(sheet.name)
			or not sheet.get("graph") is Dictionary
		):
			app._message("Invalid canvas in backup", true)
			return false
		var temp := FileAccess.create_temp(FileAccess.WRITE, "looseleaf", "json")
		if temp == null or not temp.store_string(JSON.stringify(_numbers(sheet.graph), "", false, true)):
			app._message("Cannot stage import", true)
			return false
		var source := temp.get_path_absolute()
		temp.flush()
		var graph := LooseleafGraph.new()
		if not _command(graph, "open", source):
			return false
		validated.append({"title":sheet.name, "graph":graph})
	staged = validated
	return true

func _add_copies() -> void:
	flush()
	if not local or unsaved or staged.is_empty() or not _ensure_folder(DRAFTS):
		staged.clear()
		return
	var copies := []
	for sheet in staged:
		var path := _unused_path(sheet.title)
		if not _command(sheet.graph, "save", path):
			for copy in copies:
				DirAccess.remove_absolute(copy)
			staged.clear()
			return
		copies.append(path)
	staged.clear()
	_show_page("Canvases")
	app._message("Imported %d local copies" % copies.size())
