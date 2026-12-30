extends Node
## World-space navigation and transient drawing aids. Graph edits go through the host.

const GRID := 26.0
const GUIDE_PX := 5.0
const ERASER_PX := 16.0

var app
var canvas
var minimap := Control.new()
var overlay := Control.new()
var grid := false
var guides := false
var segment := false
var bookmark := -1
var _show_map := false
var _projection := Transform2D.IDENTITY
var _axes := Vector2.INF
var _path := PackedVector2Array()
var _map_ink: Array[PackedVector2Array] = []

func setup(host) -> void:
	app = host
	canvas = host.canvas
	canvas.add_child(overlay)
	overlay.mouse_filter = Control.MOUSE_FILTER_IGNORE
	overlay.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	overlay.draw.connect(_paint_overlay)
	canvas.add_child(minimap)
	minimap.hide()
	minimap.mouse_default_cursor_shape = Control.CURSOR_CROSS
	minimap.tooltip_text = "Click to center · M to toggle minimap"
	minimap.draw.connect(_paint_map)
	minimap.gui_input.connect(_map_input)
	canvas.draw.connect(_refresh)
	canvas.gui_input.connect(_canvas_input)

func changed(op: String) -> void:
	if op in ["new", "open", "demo", "undo", "redo"]:
		bookmark = -1
	if op != "save":
		_map_ink.clear()
		_path.clear()
		_axes = Vector2.INF
	_refresh()

func open() -> void:
	_show_map = true
	_refresh()

func close() -> void:
	_show_map = false
	minimap.hide()

func is_open() -> bool:
	return _show_map

func actions() -> Array:
	return [
		["Toggle minimap", _toggle_map],
		["Toggle grid snapping", _toggle_grid],
		["Toggle alignment guides", _toggle_guides],
		["Add bookmark", add_bookmark],
		["Next bookmark", visit_bookmark.bind(1)],
		["Previous bookmark", visit_bookmark.bind(-1)],
		["Remove bookmark", remove_bookmark],
		["Eraser · Cut segment", set_segment.bind(true)],
		["Eraser · Whole stroke", set_segment.bind(false)],
		["Clear all ink", clear_ink],
	]

func handle_key(event: InputEventKey) -> bool:
	if not event.pressed or event.echo or event.alt_pressed or event.is_command_or_control_pressed():
		return false
	match event.keycode:
		KEY_G:
			if event.shift_pressed:
				_toggle_guides()
			else:
				_toggle_grid()
		KEY_J: visit_bookmark(-1 if event.shift_pressed else 1)
		KEY_M when not event.shift_pressed: _toggle_map()
		KEY_P when not event.shift_pressed: add_bookmark()
		_: return false
	return true

func _toggle_grid() -> void:
	grid = not grid
	app._message("Grid snapping " + ("on" if grid else "off"))

func _toggle_guides() -> void:
	guides = not guides
	_axes = Vector2.INF
	overlay.queue_redraw()
	app._message("Alignment guides " + ("on" if guides else "off"))

func _toggle_map() -> void:
	if _show_map:
		close()
	else:
		open()
	app._message("Minimap " + ("on" if _show_map else "off"))

func _apply(action: Dictionary) -> bool:
	return app._apply({"op":"navigation", "action":action})

func _bookmarks() -> Array:
	return app.desk.data.get("bookmarks", [])

func add_bookmark() -> void:
	var p: Vector2 = canvas.center_world()
	if _apply({"kind":"add_bookmark", "x":p.x, "y":p.y, "zoom":canvas._zoom}):
		bookmark = _bookmarks().size() - 1
		app._message("Saved bookmark %d." % (bookmark + 1))

func visit_bookmark(step: int) -> void:
	var views := _bookmarks()
	if views.is_empty():
		app._message("Add a bookmark to save this view first.")
		return
	if bookmark < 0:
		bookmark = 0 if step > 0 else views.size() - 1
	else:
		bookmark = posmod(bookmark + step, views.size())
	var view: Dictionary = views[bookmark]
	_center(Vector2(view.x, view.y), view.zoom)
	app._message("Bookmark %d of %d" % [bookmark + 1, views.size()])

func remove_bookmark() -> void:
	if bookmark < 0 or bookmark >= _bookmarks().size():
		app._message("Visit a bookmark to remove it.")
	elif _apply({"kind":"remove_bookmark", "index":bookmark}):
		app._message("Removed bookmark %d." % (bookmark + 1))
		bookmark = -1

func _center(p: Vector2, zoom: float) -> void:
	canvas._zoom = clampf(zoom, 0.001, 5.0)
	canvas._origin = canvas.size * 0.5 - p * canvas._zoom
	canvas.zoom_changed.emit(canvas._zoom)
	canvas.queue_redraw()

func _refresh() -> void:
	var area: Vector2 = canvas.size
	minimap.visible = _show_map and not app.focused and not app.capturing and canvas._tool == "select" and canvas._link == "" and area.x >= 250 and area.y >= 300
	if minimap.visible:
		minimap.size = Vector2(132, 84) if area.x < 660 or area.y < 500 else Vector2(192, 120)
		minimap.position = area - minimap.size - Vector2(16, 124 if area.x < 500 else 74)
		minimap.queue_redraw()
	if canvas._gesture != "move":
		_axes = Vector2.INF
	if canvas._gesture != "erase":
		_path.clear()
	overlay.queue_redraw()

func _paint_map() -> void:
	var box: StyleBoxFlat = app._style(app.surface, 10)
	box.set_border_width_all(1)
	box.border_color = app.border
	box.shadow_size = 6
	box.shadow_color = Color(0, 0, 0, 0.16)
	minimap.draw_style_box(box, Rect2(Vector2.ZERO, minimap.size))
	var view := Rect2(canvas._world(Vector2.ZERO), canvas.size / canvas._zoom)
	var bounds := view
	for id in canvas._nodes:
		if canvas._folded.get(id, id) == id:
			bounds = bounds.merge(canvas._visible_rect(id))
	for rect in canvas._stroke_bounds:
		bounds = bounds.merge(rect)
	var scale_xy := (minimap.size - Vector2(12, 12)) / bounds.size.max(Vector2.ONE)
	var factor := minf(scale_xy.x, scale_xy.y)
	_projection = Transform2D(0, Vector2.ONE * factor, 0, minimap.size * 0.5 - bounds.get_center() * factor)
	for id in canvas._nodes:
		if canvas._folded.get(id, id) != id:
			continue
		var rect: Rect2 = _projection * canvas._visible_rect(id)
		rect.size = rect.size.max(Vector2.ONE)
		minimap.draw_rect(rect, Color(canvas._accent(id), 0.75))
	_draw_map_ink()
	var viewport_rect := _projection * view
	minimap.draw_rect(viewport_rect, Color(app.MINT, 0.12))
	minimap.draw_rect(viewport_rect, Color(app.MINT, 0.9), false, 1.0)

# Cache small world-space previews so panning never walks every ink sample.
func _draw_map_ink() -> void:
	if _map_ink.is_empty():
		for stroke in canvas._strokes:
			var samples: Array = stroke.points
			var points := PackedVector2Array()
			var stride := maxi(1, ceili(samples.size() / 128.0))
			for i in range(0, samples.size() - 1, stride):
				points.append(Vector2(samples[i][0], samples[i][1]))
			points.append(Vector2(samples[-1][0], samples[-1][1]))
			_map_ink.append(points)
	for i in _map_ink.size():
		var pixels := _projection * _map_ink[i]
		var color := Color.hex((int(canvas._strokes[i].color) << 8) | 0xc0)
		if pixels.size() == 1:
			minimap.draw_circle(pixels[0], 1, color)
		else:
			minimap.draw_polyline(pixels, color, 1.0, true)

func _map_input(event: InputEvent) -> void:
	if event is InputEventMouse and event.device == InputEvent.DEVICE_ID_EMULATION:
		return
	if ((event is InputEventMouseButton and event.button_index == MOUSE_BUTTON_LEFT)
			or event is InputEventScreenTouch) and event.pressed:
		_center(_projection.affine_inverse() * event.position, canvas._zoom)
		minimap.accept_event()

func _card_rect(id: String) -> Rect2:
	var node: Dictionary = canvas._nodes[id]
	return Rect2(Vector2(node.x, node.y), canvas._dimensions(node))

func snap(id: String, proposed: Vector2) -> Vector2:
	_axes = Vector2.INF
	var result := (proposed / GRID).round() * GRID if grid else proposed
	if not guides or not canvas._nodes.has(id):
		return result
	var moving := {id: true}
	var anchor := _card_rect(id)
	var bounds := anchor
	for member in canvas.selected_ids():
		if canvas._nodes.has(member):
			moving[member] = true
			bounds = bounds.merge(_card_rect(member))
	bounds.position += proposed - anchor.position
	var best: Vector2 = Vector2.ONE * GUIDE_PX / canvas._zoom
	for other in canvas._nodes:
		if moving.has(other) or canvas._folded.has(other):
			continue
		var rect := _card_rect(other)
		for fraction in [0.0, 0.5, 1.0]:
			var line: Vector2 = rect.position + rect.size * fraction
			var adjust: Vector2 = line - (bounds.position + bounds.size * fraction)
			for axis in 2:
				if absf(adjust[axis]) < best[axis]:
					best[axis] = absf(adjust[axis])
					result[axis] = proposed[axis] + adjust[axis]
					_axes[axis] = line[axis]
	overlay.queue_redraw()
	return result

func _paint_overlay() -> void:
	if canvas._gesture == "move":
		var p: Vector2 = canvas._origin + _axes * canvas._zoom
		if is_finite(p.x):
			overlay.draw_line(Vector2(p.x, 0), Vector2(p.x, canvas.size.y), app.MINT)
		if is_finite(p.y):
			overlay.draw_line(Vector2(0, p.y), Vector2(canvas.size.x, p.y), app.MINT)
	if not _path.is_empty():
		var pixels: PackedVector2Array = Transform2D(0, Vector2.ONE * canvas._zoom, 0, canvas._origin) * _path
		var tint := Color(app.MINT, 0.18)
		if pixels.size() > 1:
			overlay.draw_polyline(pixels, tint, ERASER_PX * 2, true)
		overlay.draw_circle(pixels[-1], ERASER_PX, tint)
		overlay.draw_circle(pixels[-1], ERASER_PX, app.MINT, false, 1.5, true)

func set_segment(enabled: bool) -> void:
	segment = enabled
	_path.clear()
	app._choose("erase")
	app._message("Cut segment · Drag to trim ink" if segment else "Whole stroke · Drag to erase")

func clear_ink() -> void:
	if canvas._strokes.is_empty():
		app._message("There is no ink to clear.")
	elif _apply({"kind":"clear_ink"}):
		app._message("Cleared all ink. Undo to restore.")

func erase_at(p: Vector2) -> bool:
	if not segment:
		return false
	if canvas._strokes.is_empty():
		return true
	if _path.is_empty() or _path[-1].distance_to(p) * canvas._zoom >= 1.0:
		_path.append(p)
		if _path.size() == 32768:
			_finish_erase()
			_path.append(p)
	overlay.queue_redraw()
	if canvas._gesture != "erase":
		_finish_erase()
	return true

func _canvas_input(event: InputEvent) -> void:
	if _path.is_empty() or (event is InputEventMouse and event.device == InputEvent.DEVICE_ID_EMULATION):
		return
	if event is InputEventScreenTouch and (event.canceled or event.pressed):
		_path.clear()
	elif ((event is InputEventMouseButton and event.button_index == MOUSE_BUTTON_LEFT)
			or event is InputEventScreenTouch) and not event.pressed:
		erase_at(canvas._world(event.position))
		_finish_erase()

func _finish_erase() -> void:
	if _path.is_empty():
		return
	var radius: float = ERASER_PX / canvas._zoom
	var area := Rect2(_path[0], Vector2.ZERO)
	var samples := []
	for p in _path:
		area = area.expand(p)
		samples.append([p.x, p.y])
	_path.clear()
	overlay.queue_redraw()
	for bounds in canvas._stroke_bounds:
		if area.grow(radius).intersects(bounds, true):
			_apply({"kind":"cut", "path":samples, "radius":radius})
			break
