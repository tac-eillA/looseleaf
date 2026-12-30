extends Node

# UI for the native workflow engine. The graph stays in Rust even when a
# filtered library or the output viewer is open.
var app
var data: Dictionary
var revision := 0
var running := false
var last_result := {}
var images := FileDialog.new()
var image_target := ""
var recent: Array[String] = []
var modal := Window.new()
var content: VBoxContainer
var context_menu := PopupMenu.new()
var actions: Array[Callable] = []
var feedback: Label

func setup(host) -> void:
	app = host
	modal.hide()
	add_child(modal)
	add_child(images)
	images.access = FileDialog.ACCESS_FILESYSTEM
	images.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	images.filters = PackedStringArray(["*.png,*.jpg,*.jpeg,*.webp ; Images"])
	images.file_selected.connect(func(path):
		if app._apply({"op":"attach","id":image_target,"path":path}):
			app._message("Image attached"))
	modal.transient = true
	modal.exclusive = true
	modal.wrap_controls = false
	modal.theme = app.theme
	modal.close_requested.connect(modal.hide)
	modal.window_input.connect(func(event):
		if event is InputEventKey and event.pressed and event.keycode == KEY_ESCAPE:
			modal.hide())
	add_child(context_menu)
	context_menu.id_pressed.connect(func(id): actions[id].call())

func changed(snapshot: Dictionary) -> void:
	data = snapshot
	revision += 1
	last_result = {}

func _page(title: String, dimensions := Vector2i(660, 540)) -> void:
	modal.hide()
	for child in modal.get_children():
		modal.remove_child(child)
		child.queue_free()
	modal.title = title
	var panel := PanelContainer.new()
	modal.add_child(panel)
	panel.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	var box = app._style(app.surface, 0)
	box.set_content_margin_all(18)
	panel.add_theme_stylebox_override("panel", box)
	content = VBoxContainer.new()
	panel.add_child(content)
	content.add_theme_constant_override("separation", 11)
	modal.popup_centered(dimensions.min(Vector2i(app.size) - Vector2i(60, 90)))
	feedback = _label(content, "", Color("#ffac97"))
	feedback.hide()

func _label(parent: Control, text: String, color := Color.TRANSPARENT, size := 14) -> Label:
	var label := Label.new()
	parent.add_child(label)
	label.text = text
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.add_theme_color_override("font_color", app.MUTED if color == Color.TRANSPARENT else color)
	label.add_theme_font_size_override("font_size", size)
	return label

func _row(parent: Control) -> HBoxContainer:
	var row := HBoxContainer.new()
	parent.add_child(row)
	row.add_theme_constant_override("separation", 8)
	return row

func _list() -> VBoxContainer:
	var scroll := ScrollContainer.new()
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	content.add_child(scroll)
	var list := VBoxContainer.new()
	list.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.add_child(list)
	list.add_theme_constant_override("separation", 7)
	return list

func _item(parent: Container, title: String, description: String, action: Callable) -> Button:
	var button: Button = app._button(parent, title, description, action)
	button.focus_mode = Control.FOCUS_ALL
	button.alignment = HORIZONTAL_ALIGNMENT_LEFT
	button.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	button.custom_minimum_size.y = 58
	button.add_theme_stylebox_override("normal", app._style(app.hover))
	button.add_theme_stylebox_override("hover", app._style(app.border))
	button.text = title + "\n" + description.replace("\n", " ").left(120)
	return button

func _primary(row: Container, title: String, action: Callable) -> Button:
	var button: Button = app._button(row, title, "", action)
	button.add_theme_stylebox_override("normal", app._style(Color("#324b43" if app.dark else "#e3f2ec")))
	button.add_theme_color_override("font_color", app.MINT)
	return button

func _commit(command: Dictionary) -> bool:
	if app._apply(command):
		modal.hide()
		return true
	feedback.text = app.status.text
	feedback.show()
	return false

func _place(group: String, id: String) -> void:
	var point: Vector2 = app.canvas.center_world() - app.canvas.CARD * 0.5
	var cmd := {"op":"kit", "id":id} if group == "kits" else {"op":"template", "id":id, "x":point.x, "y":point.y}
	if _commit(cmd):
		app._choose("select")
		if group == "kits":
			app.canvas.fit()
			app._update_title()


func _focus(id: String) -> void:
	modal.hide()
	app._choose("select")
	app.canvas.focus_node(id)

func outline() -> void:
	_page("Canvas outline", Vector2i(490, 520))
	_label(content, "%d cards   ·   %d connections   ·   %d strokes" % [data.nodes.size(), data.edges.size(), data.strokes.size()], app.MINT)
	var list := _list()
	for node in data.nodes:
		_item(list, node.title, node.kind.capitalize() + "   ·   " + node.body, _focus.bind(node.id))

func _text(parent: Container, value: String, editable: bool) -> TextEdit:
	var field := TextEdit.new()
	parent.add_child(field)
	field.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	field.text = value
	field.editable = editable
	field.add_theme_color_override("font_readonly_color", app.fg)
	field.custom_minimum_size.y = 78
	field.size_flags_vertical = Control.SIZE_EXPAND_FILL
	field.scroll_fit_content_height = false
	return field

func brief() -> void:
	var result: Dictionary = JSON.parse_string(app.graph.brief())
	if result.get("error", ""):
		app._message(result.error, true)
		return
	_page("Canvas brief", Vector2i(760, 640))
	_label(content, "Compiled locally  ·  Text preview only", app.MINT)
	_text(content, result.text, false)
	_primary(_row(content), "Copy text", DisplayServer.clipboard_set.bind(result.text))

func run_canvas() -> void:
	if running:
		return
	if not app.graph.needs_live():
		await _start(false)
		return
	var sources: Array = JSON.parse_string(app.graph.live_sources())
	_page("Review network requests", Vector2i(550, 390))
	_label(content, "Fetch results from these services for this run?", app.fg, 17)
	var rows := _list()
	for source in sources:
		_label(rows, source.title, app.MINT)
		_label(rows, source.services, app.fg)
		if source.topic:
			_label(rows, source.topic, app.fg)
	var reviewed := revision
	_primary(_row(content), "Fetch & run", func():
		modal.hide()
		if reviewed == revision:
			_start(true))

func _start(live: bool) -> void:
	if running:
		return
	var error: String = app.graph.start_live() if live else app.graph.start_run()
	if error:
		app._message(error, true)
		return
	running = true
	var started := revision
	app.run_button.text = "Running…"
	app.run_button.disabled = true
	var reply := ""
	while reply.is_empty():
		await get_tree().create_timer(0.08).timeout
		reply = app.graph.poll_run()
	running = false
	app._update_title()
	if revision != started:
		app._message("Canvas changed during run. Run again for current results.")
		return
	var report: Dictionary = JSON.parse_string(reply)
	last_result = report
	app.canvas.set_results(report)
	if modal.visible or app.editor.visible or app.files.visible or app.confirm.visible or images.visible or app.commands.is_open() or app.library_panel.is_open() or app.automation.is_open() or app.png.visible:
		app._message("Run finished  ·  Ctrl/Cmd K → Last results")
		return
	_results(report)

func _results(report: Dictionary) -> void:
	app.results.open(report)

func _action(label: String, callback: Callable) -> void:
	context_menu.add_item(label, actions.size())
	actions.append(callback)

func context(node: Dictionary, at: Vector2) -> void:
	context_menu.clear()
	actions.clear()
	if node.get("code", "") != "":
		_action("Inputs", inspect.bind(node))
		_action("Edit function", _code.bind(node))
	_action("Save as function…", app.library_panel.save_cards.bind(node.id))
	_action("Edit card", app._edit.bind(node))
	_action("Attach image…", attach.bind(node.id))
	if node.images.size():
		_action("View images (%d)" % node.images.size(), gallery.bind(node))
	_action("Duplicate", app.canvas.duplicate_selection)
	for edge in data.edges:
		if edge.from == node.id or edge.to == node.id:
			var other = edge.from if edge.to == node.id else edge.to
			for peer in data.nodes:
				if peer.id == other:
					var pin = " · " + str(edge.input) if edge.get("input") else ""
					_action("Disconnect " + peer.title.left(32) + pin, app._apply.bind({"op":"disconnect", "id":edge.id}))
					break
	context_menu.add_separator()
	_action("Delete", app.canvas.delete_selection)
	context_menu.popup(Rect2i(Vector2i(at), Vector2i.ZERO))

func inspect(node: Dictionary) -> void:
	_page(node.title, Vector2i(560, 510))
	_label(content, node.body.left(200))
	var list := _list()
	var fields := {}
	for pin in node.input_order:
		var incoming: bool = data.edges.any(func(e): return e.to == node.id and e.get("input") == pin)
		_label(list, pin + ("   ·   connected" if incoming else ""), app.MINT)
		var field := _text(list, node.inputs[pin], not incoming)
		field.size_flags_vertical = Control.SIZE_FILL
		fields[pin] = field
	var row := _row(content)
	_primary(row, "Apply inputs", _apply_inputs.bind(node.id, fields))
	app._button(row, "Edit function", "", _code.bind(node))
	app._button(row, "Edit card", "", func():
		modal.hide()
		app._edit(node))

func _apply_inputs(id: String, fields: Dictionary) -> void:
	var values := {}
	for key in fields:
		if fields[key].editable:
			values[key] = fields[key].text
	_commit({"op":"inputs", "id":id, "values":values})

func _code(node: Dictionary) -> void:
	_page("Function  ·  " + node.title, Vector2i(730, 580))
	_label(content, "Inputs    " + ", ".join(node.inputs.keys()) + "\nOutputs    " + ", ".join(node.outputs), app.MINT)
	var field := _text(content, node.code, true)
	_primary(_row(content), "Apply Lua", func(): _commit({"op":"code", "id":node.id, "code":field.text}))

func wire(source: Dictionary, target: Dictionary) -> void:
	_page("Connect cards", Vector2i(500, 260))
	var selectors := []
	if source.outputs.size() and target.inputs.size():
		for node in [source, target]:
			_label(content, node.title, app.MINT)
			var picker := OptionButton.new()
			content.add_child(picker)
			for pin in (source.outputs if selectors.is_empty() else target.input_order):
				picker.add_item(pin)
			selectors.append(picker)
	else:
		_label(content, "Connect %s to %s as a dependency?" % [source.title, target.title])
	var row := _row(content)
	if selectors.size() == 2:
		_primary(row, "Wire values", func():
			_commit({"op":"wire", "from":source.id, "to":target.id, "output":selectors[0].text, "input":selectors[1].text}))
	app._button(row, "Add dependency", "", func():
		_commit({"op":"connect", "from":source.id, "to":target.id}))

func show_last() -> void:
	if last_result.is_empty():
		app._message("Run this canvas to see results")
	else:
		_results(last_result)

func remember(path: String) -> void:
	recent.erase(path)
	recent.push_front(path)
	if recent.size() > 10:
		recent.pop_back()

func home() -> void:
	_page("Canvases", Vector2i(600, 540))
	var row := _row(content)
	_primary(row, "New canvas", _switch.bind("new"))
	app._button(row, "Open file…", "", _switch.bind("open"))
	app._button(row, "Last results", "", func():
		modal.hide()
		show_last())
	var list := _list()
	if recent.size():
		_label(list, "RECENT IN THIS SESSION", app.MINT, 12)
		for path in recent:
			_item(list, path.get_file(), path.get_base_dir(), _switch.bind("recent:" + path))
	_label(list, "START A FRESH CANVAS", app.MINT, 12)
	for kit in JSON.parse_string(app.graph.catalog()).kits:
		_item(list, kit.title, kit.description, _switch.bind("example:" + kit.id))
	_item(list, "Field recording", "Sketch and plan a sound walk", _switch.bind("demo"))

func _switch(op: String) -> void:
	modal.hide()
	app._replace(op)

func attach_selected() -> void:
	var id: String = app.canvas.selected_id()
	if id.is_empty():
		app._message("Select a card to attach an image")
	else:
		attach(id)

func attach(id: String) -> void:
	image_target = id
	images.popup_centered_ratio(0.75)

func gallery(node: Dictionary, index := 0) -> void:
	_page("%s   ·   %d / %d" % [node.title, index + 1, node.images.size()], Vector2i(750, 580))
	var id: String = node.images[index]
	var raw: PackedByteArray = app.graph.image_bytes(id)
	var image := Image.new()
	var error := ERR_FILE_UNRECOGNIZED
	if raw.slice(0, 4).get_string_from_ascii() == "RIFF":
		error = image.load_webp_from_buffer(raw)
	elif raw.size() and raw[0] == 0xff:
		error = image.load_jpg_from_buffer(raw)
	else:
		error = image.load_png_from_buffer(raw)
	if error == OK:
		var preview := TextureRect.new()
		preview.texture = ImageTexture.create_from_image(image)
		preview.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
		preview.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
		preview.size_flags_vertical = Control.SIZE_EXPAND_FILL
		content.add_child(preview)
	else:
		_label(content, "Cannot preview this image")
	var row := _row(content)
	if node.images.size() > 1:
		app._button(row, "Previous", "", gallery.bind(node, posmod(index - 1, node.images.size())))
		app._button(row, "Next", "", gallery.bind(node, (index + 1) % node.images.size()))
	app._button(row, "Remove from card", "", func():
		_commit({"op":"detach", "id":node.id, "image_id":id}))

func new_function() -> void:
	_page("New function", Vector2i(640, 550))
	var entries := {}
	for item in [["Title", "My function"], ["Description", "Pass a value through."],
			["Inputs", "value"], ["Outputs", "result"]]:
		var row := _row(content)
		var label := _label(row, item[0], app.fg)
		label.custom_minimum_size.x = 110
		var field := LineEdit.new()
		row.add_child(field)
		field.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		field.text = item[1]
		entries[item[0]] = field
	_label(content, "Separate port names with commas. Lua runs only when you run the canvas.")
	var code := _text(content, "return function(input)\n    return { result = input.value }\nend", true)
	_primary(_row(content), "Add function", func():
		var point: Vector2 = app.canvas.center_world() - app.canvas.CARD * 0.5
		var spec := {"title":entries.Title.text, "description":entries.Description.text,
			"blueprint":{"inputs":_names(entries.Inputs.text), "outputs":_names(entries.Outputs.text), "code":code.text}}
		if _commit({"op":"create_function", "x":point.x, "y":point.y, "template":spec}):
			app._choose("select")
			if not app.inspector.is_open():
				app.inspect_panel())
	entries.Title.grab_focus()
	entries.Title.select_all()

func _names(value: String) -> Array:
	return Array(value.split(",", false)).map(func(part): return part.strip_edges())
