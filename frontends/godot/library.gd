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
const FUNCTIONS := "user://functions"
const JOBS := "user://jobs"
var local := LooseleafLocal.new()
var picker := FileDialog.new()
var exporting := ""

func setup(host) -> void:
	app = host
	add_child(picker)
	picker.access = FileDialog.ACCESS_FILESYSTEM
	picker.filters = PackedStringArray(["*.json ; Looseleaf function"])
	picker.file_selected.connect(_picked)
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
	footer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	footer.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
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
		var tools := _row(content, 36)
		search.placeholder_text = "Search functions…"
		search.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		search.clear_button_enabled = true
		search.custom_minimum_size.y = 36
		search.add_theme_color_override("font_color", ink)
		search.add_theme_color_override("font_placeholder_color", muted)
		search.add_theme_color_override("caret_color", ink)
		var style := _surface(soft, line)
		style.set_content_margin_all(8)
		search.add_theme_stylebox_override("normal", style)
		search.add_theme_stylebox_override("focus", StyleBoxEmpty.new())
		tools.add_child(search)
		_button(tools, "Save cards…", save_cards).custom_minimum_size = Vector2(96, 32)
		_button(tools, "Import…", _import).custom_minimum_size = Vector2(78, 32)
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
	if section == "Functions":
		for item in records(FUNCTIONS):
			var row := _row(list, 60)
			var card := _button(row, item.name + "\n" + item.description.replace("\n", " "), _review.bind(item))
			card.custom_minimum_size.y = 58
			card.alignment = HORIZONTAL_ALIGNMENT_LEFT
			card.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
			card.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			var style := _surface(soft, line)
			style.set_content_margin_all(10)
			card.add_theme_stylebox_override("normal", style)
			_button(row, "Export…", _export.bind(item)).custom_minimum_size = Vector2(74, 32)
			entries[card] = (item.name + " " + item.description).to_lower()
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
		if button.get_parent() is HBoxContainer:
			button.get_parent().visible = button.visible
		found = found or button.visible
	footer.text = "Press Enter to choose the first match." if found else "No matching functions."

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

func actions() -> Array:
	return [["Library · Saved functions", functions], ["Save cards as function…", save_cards],
		["Import function…", _import]]

func functions() -> void:
	app.library()
	_page("Functions")

func records(folder: String) -> Array:
	var items := []
	if not DirAccess.dir_exists_absolute(folder):
		return items
	var files := DirAccess.get_files_at(folder)
	files.reverse()
	for file in files:
		if not file.ends_with(".json"):
			continue
		var path := folder.path_join(file)
		var result: Dictionary = JSON.parse_string(local.read_document(ProjectSettings.globalize_path(path)))
		if result.has("error"):
			continue
		var doc: Dictionary = JSON.parse_string(result.document)
		items.append({"name":doc.name, "description":doc.description, "path":path})
	return items

func store_document(folder: String, document: String) -> String:
	if DirAccess.make_dir_recursive_absolute(folder) != OK:
		return "Could not create the local library."
	var file := "%d-%d.json" % [int(Time.get_unix_time_from_system() * 1000), randi()]
	return local.write_document(ProjectSettings.globalize_path(folder.path_join(file)), document)

func save_cards(endpoint := "", job := false) -> void:
	close()
	var desk = app.desk
	desk._page("Save local job" if job else "Save as function", Vector2i(560, 430))
	var title := LineEdit.new()
	title.placeholder_text = "Name"
	desk.content.add_child(title)
	var scope := OptionButton.new()
	var selected: Array = app.canvas.selected_ids()
	if endpoint.is_empty() and not job:
		endpoint = app.canvas.selected_id()
	if not endpoint.is_empty():
		for node in desk.data.nodes:
			if node.id == endpoint:
				title.text = node.title
		if selected.size() > 1:
			scope.add_item("Selection · %d cards" % selected.size(), 3)
		scope.add_item("Current card", 1)
		scope.add_item("Current card and its dependencies", 2)
	scope.add_item("All cards on this canvas", 0)
	desk.content.add_child(scope)
	var description: TextEdit = desk._text(desk.content, "", true)
	description.placeholder_text = "Description (optional)"
	desk._label(desk.content, "Includes stored inputs, code, wires and attached images. Excludes ink and build instructions. Saving grants no permission to run.")
	desk._primary(desk._row(desk.content), "Save job" if job else "Save function", func():
		var ids := []
		match scope.get_selected_id():
			1, 2: ids = [endpoint]
			3: ids = selected
		var reply: Dictionary = JSON.parse_string(local.capture(app.graph, title.text, description.text, JSON.stringify(ids), scope.get_selected_id() == 2))
		var error: String = reply.get("error", "")
		if error.is_empty():
			error = store_document(JOBS if job else FUNCTIONS, reply.document)
		if error:
			desk.feedback.text = error
			desk.feedback.show()
			return
		desk.modal.hide()
		if job:
			app.automation.open()
		else:
			functions())
	title.grab_focus()
	title.select_all()

func _import() -> void:
	exporting = ""
	picker.title = "Import a copy · No code will run"
	picker.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	picker.current_file = ""
	picker.popup_centered_ratio(0.7)

func _export(item: Dictionary) -> void:
	var reply: Dictionary = JSON.parse_string(local.read_document(ProjectSettings.globalize_path(item.path)))
	if reply.has("error"):
		footer.text = reply.error
		return
	exporting = reply.document
	picker.title = "Export function with stored inputs and images"
	picker.file_mode = FileDialog.FILE_MODE_SAVE_FILE
	picker.current_file = item.name.validate_filename() + ".json"
	picker.popup_centered_ratio(0.7)

func _picked(path: String) -> void:
	var error := ""
	if exporting:
		error = local.write_document(path, exporting)
		exporting = ""
		if error.is_empty():
			footer.text = "Exported " + path.get_file()
	else:
		var reply: Dictionary = JSON.parse_string(local.read_document(path))
		error = reply.get("error", "")
		if error.is_empty():
			error = store_document(FUNCTIONS, reply.document)
		if error.is_empty():
			functions()
			footer.text = "Imported a local copy. Review its code before running."
	if error:
		if is_open():
			footer.text = error
		else:
			app._message(error, true)

func review_text(doc: Dictionary) -> String:
	var parts := PackedStringArray()
	var names := {}
	for node in doc.graph.nodes:
		names[node.id] = node.title
	for edge in doc.graph.edges:
		var output := "." + str(edge.output) if edge.has("output") else ""
		var input := "." + str(edge.input) if edge.has("input") else ""
		parts.append(names[edge.from] + output + "  →  " + names[edge.to] + input)
	for node in doc.graph.nodes:
		parts.append(node.title + "\n" + node.body)
		if node.has("blueprint") and node.blueprint:
			parts.append("Inputs  " + JSON.stringify(node.get("input_values", {})) + "\n" + node.blueprint.code)
	return "\n\n".join(parts)

func _review(item: Dictionary) -> void:
	var reply: Dictionary = JSON.parse_string(local.read_document(ProjectSettings.globalize_path(item.path)))
	if reply.has("error"):
		footer.text = reply.error
		return
	close()
	var doc: Dictionary = JSON.parse_string(reply.document)
	var desk = app.desk
	desk._page("Saved function", Vector2i(690, 520))
	desk._label(desk.content, doc.name.left(100), app.fg, 17)
	desk._label(desk.content, "%d cards  ·  %d connections  ·  Review before running" % [doc.graph.nodes.size(), doc.graph.edges.size()])
	desk._text(desk.content, review_text(doc), false)
	var row: HBoxContainer = desk._row(desk.content)
	desk._primary(row, "Add a copy", func():
		if desk._commit({"op":"insert_function", "document":reply.document}):
			app._choose("select")
			app.canvas.fit())
	app._button(row, "Back", "", func():
		desk.modal.hide()
		functions())
	app._button(row, "Delete…", "", func():
		desk._page("Delete saved function?", Vector2i(470, 220))
		desk._label(desk.content, "Remove “%s” from the library? Canvas copies will remain." % doc.name.left(70))
		desk._primary(desk._row(desk.content), "Delete permanently", func():
			if DirAccess.remove_absolute(item.path) != OK:
				desk.feedback.text = "Could not remove this function."
				desk.feedback.show()
				return
			desk.modal.hide()
			functions()))
