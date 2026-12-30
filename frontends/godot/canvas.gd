extends Control

## Only gesture previews live here. The host commits edits and returns a fresh snapshot.
signal requested(command: Dictionary)
signal edit_requested(node: Dictionary)
signal wire_requested(source: Dictionary, target: Dictionary)
signal context_requested(node: Dictionary, at: Vector2)
signal zoom_changed(value: float)

signal capture_requested(rect: Rect2)

# Mirrors crates/editor/src/editor/geometry.rs and design/card.rs.
const CARD := Vector2(236, 128)
const FUNCTION_BODY := 118.0
const PIN_ROW := 30.0
const PAPER := Color("#f8f8f8")
const ICONS := {
	"note":preload("res://icons/note.svg"),
	"system":preload("res://icons/box.svg"),
	"function":preload("res://icons/code.svg")
}
const ACCENT := {
	"note":[Color("#794611"), Color("#f6c18b")],
	"system":[Color("#126347"), Color("#7adabe")],
	"function":[Color("#1c528a"), Color("#98c3f1")]
}
const BADGE := {
	"note":[Color("#faeedc"), Color("#473627")],
	"system":[Color("#ddf1ea"), Color("#213e37")],
	"function":[Color("#e3effa"), Color("#263747")]
}

var _font := SystemFont.new()
var _dark := false
var _results := {}
var _links := {}
var _hover := ""
var _link_pin := ""
var _body_color: Color
var _secondary: Color
var _text: Color
var _divider: Color
var ink_color: int = 0x9be4c3
var ink_width: float = 4.0
var _nodes := {}
var _edges := []
var _strokes := []
var _tool := "select"
var navigation
var _selected := ""
var _selection := {}
var _frames := []
var _membership := {}
var _folded := {}
var _stroke_bounds := []
var _link := ""
var _gesture := ""
var _down := Vector2.ZERO
var _pointer := Vector2.ZERO
var _drag_delta := Vector2.ZERO
var _points := []
var _touches := {}
var _hold := Timer.new()
var _origin := Vector2.ZERO
var _zoom := 1.0



func _ready() -> void:
	_font.font_names = ["Arial", "Liberation Sans", "Helvetica Neue", "Noto Sans"]
	_font.hinting = TextServer.HINTING_LIGHT
	set_dark(_dark)
	mouse_exited.connect(func(): _hover = ""; queue_redraw())
	mouse_filter = Control.MOUSE_FILTER_STOP
	get_window().focus_exited.connect(_cancel)
	_hold.one_shot = true
	_hold.wait_time = 0.55
	add_child(_hold)
	_hold.timeout.connect(func(): _context(_down))


func set_dark(value: bool) -> void:
	_dark = value
	_body_color = Color("#252525") if value else Color.WHITE
	_text = Color("#f4f4f4") if value else Color("#181818")
	_secondary = Color("#cdcdcd") if value else Color("#414141")
	_divider = Color("#353535") if value else Color("#e5e5e5")
	queue_redraw()


func set_results(report: Dictionary) -> void:
	_results.clear()
	for result in report.get("results", []):
		var text: String = result.text
		_results[result.id] = "Failed" if text.begins_with("Failed:") else (
			"Blocked" if text.begins_with("Blocked:") else "Complete")
	queue_redraw()


func set_graph(data: Dictionary) -> void:
	_links.clear()
	_results.clear()
	_nodes.clear()
	for node in data.nodes:
		_nodes[node.id] = node
		_links[node.id] = {"incoming":0, "outgoing":0, "pins":{}}
	for edge in data.edges:
		_links[edge.from].outgoing += 1
		_links[edge.to].incoming += 1
		if edge.get("input"):
			_links[edge.to].pins[edge.input] = true
	_edges = data.edges
	_strokes = data.strokes
	_stroke_bounds.clear()
	for stroke in _strokes:
		var first: Array = stroke.points[0]
		var bounds := Rect2(first[0], first[1], 0, 0)
		for point in stroke.points:
			bounds = bounds.expand(Vector2(point[0], point[1]))
		_stroke_bounds.append(bounds.grow(stroke.width))
	_frames = data.get("frames", [])
	_membership.clear()
	_folded.clear()
	for frame in _frames:
		for id in frame.nodes:
			_membership[id] = frame
			if frame.collapsed:
				_folded[id] = frame.nodes[0]
	_select(_selection.keys(), _selected)
	if not _nodes.has(_link):
		_link = ""
	queue_redraw()


func select_node(id: String) -> void:
	_select([id], id)


func _select(ids: Array, primary := "") -> void:
	_selection.clear()
	for id in ids:
		if not _nodes.has(id) or _selection.has(id):
			continue
		if _folded.has(id):
			for member in _membership[id].nodes:
				_selection[member] = true
		else:
			_selection[id] = true
	_selected = primary if _selection.has(primary) else ("" if _selection.is_empty() else _selection.keys()[0])
	queue_redraw()


func selected_ids() -> Array:
	return _selection.keys()


func selected_id() -> String:
	return _selected


func focus_node(id: String) -> void:
	if not _nodes.has(id):
		return
	_cancel()
	select_node(id)
	_zoom = clampf(_zoom, 1.0, 1.5)
	_origin = size * 0.5 - _visible_rect(id).get_center() * _zoom
	zoom_changed.emit(_zoom)


func _context(p: Vector2) -> void:
	_cancel()
	var id := _hit(_world(p))
	if id != "":
		if not _selection.has(id):
			select_node(id)
		else:
			_selected = id
		context_requested.emit(_nodes[id], p)


func set_tool(name: String) -> void:
	_cancel()
	_tool = name
	_update_cursor()


func _cancel() -> void:
	_hold.stop()
	_gesture = ""
	_link = ""
	_touches.clear()
	_drag_delta = Vector2.ZERO
	_points = []
	_update_cursor()
	queue_redraw()


func _update_cursor() -> void:
	if _gesture in ["pan", "move"]:
		mouse_default_cursor_shape = CURSOR_DRAG
	elif _tool == "pan":
		mouse_default_cursor_shape = CURSOR_MOVE
	elif _tool == "select":
		mouse_default_cursor_shape = CURSOR_ARROW
	else:
		mouse_default_cursor_shape = CURSOR_CROSS


func _world(p: Vector2) -> Vector2:
	return (p - _origin) / _zoom


func center_world() -> Vector2:
	return _world(size * 0.5)


func fit() -> void:
	var bounds := Rect2()
	var empty := true
	for id in _nodes:
		if _membership.has(id):
			continue
		var rect := _rect(id)
		bounds = rect if empty else bounds.merge(rect)
		empty = false
	for frame in _frames:
		var rect := _frame_rect(frame)
		bounds = rect if empty else bounds.merge(rect)
		empty = false
	for area in _stroke_bounds:
		bounds = area if empty else bounds.merge(area)
		empty = false
	var room := (size - Vector2(88, 152)).max(Vector2.ONE)
	_zoom = clampf(minf(room.x / maxf(bounds.size.x, 1), room.y / maxf(bounds.size.y, 1)), 0.001, 1.08)
	if empty:
		_zoom = 1.0
	_origin = size * 0.5 - bounds.get_center() * _zoom
	zoom_changed.emit(_zoom)
	queue_redraw()


func zoom_by(factor: float, anchor := size * 0.5) -> void:
	var before := _world(anchor)
	_zoom = clampf(_zoom * factor, minf(_zoom, 0.05), 5.0)
	_origin = anchor - before * _zoom
	zoom_changed.emit(_zoom)
	queue_redraw()


func _position(id: String) -> Vector2:
	var node: Dictionary = _nodes[id]
	var pos := Vector2(node.x, node.y)
	return pos + _drag_delta if _selection.has(id) else pos


func _dimensions(node: Dictionary) -> Vector2:
	if node.kind == "system":
		return Vector2(CARD.x, 108)
	if node.kind == "function":
		var rows := maxi(node.get("inputs", {}).size(), node.get("outputs", []).size())
		return Vector2(CARD.x, FUNCTION_BODY + PIN_ROW * rows)
	return CARD


func _rect(id: String) -> Rect2:
	return Rect2(_position(id), _dimensions(_nodes[id]))


func _names(node: Dictionary, output: bool) -> Array:
	if output:
		return node.get("outputs", [])
	return node.get("input_order", node.get("inputs", {}).keys())


func _jack(id: String, output: bool, pin: String) -> Vector2:
	var rect := _rect(id)
	var index := _names(_nodes[id], output).find(pin)
	var y := rect.size.y * 0.5 if index < 0 else FUNCTION_BODY + (index + 0.5) * PIN_ROW
	return rect.position + Vector2(rect.size.x if output else 0, y)


func _jack_at(p: Vector2, output: bool) -> Dictionary:
	var reach := maxf(12, 6.5 * _zoom + 5.5) / _zoom
	for id in _nodes:
		if _folded.has(id) or not _rect(id).grow(reach).has_point(p):
			continue
		var names := _names(_nodes[id], output)
		for pin in (names if names else [""]):
			if _jack(id, output, pin).distance_to(p) <= reach:
				return {"id":id, "pin":pin}
	return {}


func _hit(p: Vector2) -> String:
	if not _selected.is_empty() and not _folded.has(_selected) and _rect(_selected).has_point(p):
		return _selected
	var ids := _nodes.keys()
	ids.reverse()
	for id in ids:
		if not _folded.has(id) and _rect(id).has_point(p):
			return id
	return ""


func _select_all() -> void:
	_select(_nodes.keys())


func _batch(op: String) -> void:
	requested.emit({"op":op, "ids":selected_ids()})


func delete_selection() -> void:
	_batch("delete_selection")


func duplicate_selection() -> void:
	_insert("duplicate_selection")


func _insert(op: String) -> void:
	# The host synchronously refreshes our snapshot on success.
	var count := _nodes.size()
	_batch(op)
	if _nodes.size() <= count:
		return
	var added := _nodes.keys().slice(count)
	_select(added)
	var viewport := Rect2(_world(Vector2.ZERO), size / _zoom)
	for id in added:
		if viewport.intersects(_visible_rect(id)):
			return
	_origin = size * 0.5 - _visible_rect(_selected).get_center() * _zoom


func _toggle_frame() -> void:
	if _membership.has(_selected):
		_select(_membership[_selected].nodes, _selected)
	if _selected != "":
		requested.emit({"op":"toggle_frame", "id":_selected})


func actions() -> Array:
	return [
		["Select all nodes", _select_all],
		["Copy selected nodes", _batch.bind("copy")],
		["Paste nodes", _insert.bind("paste")],
		["Duplicate selected nodes", duplicate_selection],
		["Delete selection", delete_selection],
		["Group into frame", _batch.bind("group")],
		["Ungroup frame", _batch.bind("ungroup")],
		["Collapse or expand frame", _toggle_frame],
		["Align left", _arrange.bind(0, 0.0)],
		["Align horizontal centers", _arrange.bind(0, 0.5)],
		["Align right", _arrange.bind(0, 1.0)],
		["Align top", _arrange.bind(1, 0.0)],
		["Align vertical centers", _arrange.bind(1, 0.5)],
		["Align bottom", _arrange.bind(1, 1.0)],
		["Distribute horizontally", _arrange.bind(0, -1.0)],
		["Distribute vertically", _arrange.bind(1, -1.0)],
	]


func handle_key(event: InputEventKey) -> bool:
	if not event.pressed or event.echo or event.alt_pressed:
		return false
	var focus := get_viewport().gui_get_focus_owner()
	if focus is TextEdit or focus is LineEdit:
		return false
	if event.keycode == KEY_ESCAPE:
		var handled := _gesture != "" or _link != "" or _selected != ""
		_cancel()
		select_node("")
		return handled
	if _gesture != "":
		return false
	if event.is_command_or_control_pressed():
		match event.keycode:
			KEY_A: _select_all()
			KEY_C: _batch("copy")
			KEY_V: _insert("paste")
			KEY_D: duplicate_selection()
			KEY_G: _batch("ungroup" if event.shift_pressed else "group")
			_: return false
	elif _selected == "":
		return false
	elif event.keycode == KEY_H and _membership.has(_selected):
		_toggle_frame()
	elif event.keycode in [KEY_ENTER, KEY_KP_ENTER]:
		if _folded.has(_selected):
			_toggle_frame()
		else:
			edit_requested.emit(_nodes[_selected])
	elif event.keycode in [KEY_DELETE, KEY_BACKSPACE]:
		delete_selection()
	else:
		return false
	return true


# Whole frames reserve their expanded footprint, including when collapsed.
# Partial selections inside an expanded frame arrange their cards separately.
func _arrange(axis: int, fraction: float) -> void:
	var groups := {}
	for frame in _frames:
		if frame.nodes.all(func(id): return _selection.has(id)):
			for id in frame.nodes:
				groups[id] = frame.nodes[0]
	var units := {}
	var bounds := Rect2()
	for id in _nodes:
		if not _selection.has(id):
			continue
		var key: String = groups.get(id, id)
		var rect := _rect(id)
		bounds = rect if units.is_empty() else bounds.merge(rect)
		if not units.has(key):
			units[key] = {"rect":rect, "ids":[]}
		var unit: Dictionary = units[key]
		unit.rect = unit.rect.merge(rect)
		unit.ids.append(id)
	var ordered := units.values()
	var distribute := fraction < 0
	if ordered.size() < (3 if distribute else 2):
		return
	var cursor := 0.0
	var gap := 0.0
	if distribute:
		ordered.sort_custom(func(a, b): return a.rect.position[axis] < b.rect.position[axis])
		cursor = ordered.front().rect.position[axis]
		var room: float = ordered.back().rect.end[axis] - cursor
		for unit in ordered:
			room -= unit.rect.size[axis]
		gap = 26.0 if room < 0 else room / (ordered.size() - 1)
	var positions := []
	for unit in ordered:
		var rect: Rect2 = unit.rect
		var target := cursor if distribute else bounds.position[axis] + fraction * (bounds.size[axis] - rect.size[axis])
		cursor += rect.size[axis] + gap
		var delta := target - rect.position[axis]
		if is_zero_approx(delta):
			continue
		for id in unit.ids:
			var pos := _position(id)
			pos[axis] += delta
			positions.append([id, pos.x, pos.y])
	if positions:
		requested.emit({"op":"move_selection", "positions":positions})


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouse and event.device == InputEvent.DEVICE_ID_EMULATION:
		return
	if event is InputEventMouseButton:
		if event.button_index in [MOUSE_BUTTON_WHEEL_UP, MOUSE_BUTTON_WHEEL_DOWN]:
			if event.pressed:
				zoom_by(1.12 if event.button_index == MOUSE_BUTTON_WHEEL_UP else 1.0 / 1.12, event.position)
		elif event.button_index == MOUSE_BUTTON_LEFT or event.button_index == MOUSE_BUTTON_MIDDLE:
			if event.pressed:
				_begin(event.position, event.double_click, event.button_index == MOUSE_BUTTON_MIDDLE, event.shift_pressed)
			else:
				_finish(event.position)
		elif event.button_index == MOUSE_BUTTON_RIGHT and event.pressed:
			_context(event.position)
	elif event is InputEventMouseMotion:
		_motion(event.position, event.pressure)
	elif event is InputEventMagnifyGesture:
		zoom_by(event.factor, event.position)
	elif event is InputEventPanGesture:
		_origin -= event.delta * 24.0
		queue_redraw()
	elif event is InputEventScreenTouch:
		if event.canceled:
			_cancel()
		elif event.pressed:
			if _touches.is_empty():
				_begin(event.position, event.double_tap, false)
				if _gesture == "move":
					_hold.start()
			else:
				_hold.stop()
				_link = ""
				_gesture = ""
				_drag_delta = Vector2.ZERO
				_points = []
				queue_redraw()
			_touches[event.index] = event.position
		elif _touches.erase(event.index) and _touches.is_empty():
			_finish(event.position)
	elif event is InputEventScreenDrag and _touches.has(event.index):
		var old: Vector2 = _touches[event.index]
		_touches[event.index] = event.position
		if _touches.size() == 2:
			var ids := _touches.keys()
			var other: Vector2 = _touches[ids[1] if ids[0] == event.index else ids[0]]
			zoom_by(event.position.distance_to(other) / maxf(1, old.distance_to(other)), (other + old) / 2)
			_origin += (event.position - old) / 2
		elif _touches.size() == 1:
			_motion(event.position, event.pressure)


func _begin(p: Vector2, twice: bool, middle: bool, additive := false) -> void:
	_down = p
	_pointer = p
	var world := _world(p)
	if middle or Input.is_key_pressed(KEY_SPACE) or _tool == "pan":
		_gesture = "pan"
	elif _tool == "capture":
		_gesture = "capture"
	elif _tool == "ink":
		_gesture = "ink"
		_points = [[world.x, world.y, 1.0]]
	elif _tool == "erase":
		_gesture = "erase"
		_erase(world)
	else:
		var jack := _jack_at(world, true)
		var id: String = jack.get("id", _hit(world))
		if _tool == "select" and not jack:
			var frame := _frame_at(world) if id == "" else {}
			if frame or additive:
				_select_gesture(id, frame, twice, additive)
				_update_cursor()
				return
		if id == "" or not _selection.has(id) or jack or twice or _tool == "connect":
			select_node(id)
		else:
			_selected = id
		if jack and _tool == "select":
			_link = id
			_link_pin = jack.pin
			_gesture = "link"
		elif _tool == "connect":
			_link_pin = jack.get("pin", "")
			if _link != "" and id != "" and id != _link:
				_connect_nodes(_link, id)
				_link = ""
			else:
				_link = id
				_gesture = "link" if id != "" else ""
		elif id == "":
			_gesture = "pan"
		elif twice:
			edit_requested.emit(_nodes[id])
		else:
			_gesture = "move"
	_update_cursor()
	queue_redraw()


func _select_gesture(id: String, frame: Dictionary, twice: bool, additive: bool) -> void:
	if id == "" and not frame:
		_gesture = "box"
		return
	var members: Array = frame.nodes if frame else [id]
	if additive:
		var ids := _selection.duplicate()
		var remove := members.all(func(member): return ids.has(member))
		for member in members:
			if remove:
				ids.erase(member)
			else:
				ids[member] = true
		_select(ids.keys())
		return
	_select(members)
	if twice or _world(_down).x < _frame_rect(frame).position.x + 32:
		_toggle_frame()
	else:
		_gesture = "move"


func _move_delta(p: Vector2) -> Vector2:
	var delta := (p - _down) / _zoom
	if navigation and _selected != "":
		var node: Dictionary = _nodes[_selected]
		var base := Vector2(node.x, node.y)
		return navigation.snap(_selected, base + delta) - base
	return delta


func _connect_nodes(source: String, target: String) -> void:
	if _has_ports(_nodes[source]) or _has_ports(_nodes[target]):
		wire_requested.emit(_nodes[source], _nodes[target])
	else:
		requested.emit({"op":"connect", "from":source, "to":target})


func _motion(p: Vector2, pressure: float) -> void:
	if not _hold.is_stopped():
		if p.distance_to(_down) < 8:
			return
		_hold.stop()
	var world := _world(p)
	match _gesture:
		"move":
			_drag_delta = _move_delta(p)
		"pan":
			_origin += p - _pointer
		"ink":
			if p.distance_to(_pointer) < 0.45 or _points.size() >= 32000:
				return
			var value := pressure if pressure > 0 else 1.0
			if _points.size() == 1:
				_points[0][2] = value
			_points.append([world.x, world.y, value])
		"erase":
			_erase(world)
		"capture", "box":
			pass
		_:
			if _link == "":
				var id := _hit(world)
				if id != _hover:
					_hover = id
					queue_redraw()
				return
	_pointer = p
	queue_redraw()


func _finish(p: Vector2) -> void:
	var tapped := not _hold.is_stopped()
	_hold.stop()
	var op := _gesture
	_gesture = ""
	_drag_delta = Vector2.ZERO
	if op == "box" and p.distance_to(_down) >= 3:
		var rect := Rect2(_world(_down), (p - _down) / _zoom).abs()
		var ids := selected_ids()
		for id in _nodes:
			if _folded.get(id, id) == id and rect.intersects(_visible_rect(id), true):
				ids.append(id)
		_select(ids)
	elif op == "capture":
		var rect := Rect2(_down, p - _down).abs().intersection(Rect2(Vector2.ZERO, size))
		if rect.size.x >= 4 and rect.size.y >= 4:
			capture_requested.emit(rect)
	elif op == "link" and _link != "" and (_tool == "select" or p.distance_to(_down) > 8):
		var world := _world(p)
		var jack := _jack_at(world, false)
		var target: String = jack.get("id", _hit(world))
		if target != "" and target != _link:
			if _link_pin != "" and jack.get("pin", "") != "":
				requested.emit({"op":"wire","from":_link,"to":target,"output":_link_pin,"input":jack.pin})
			else:
				_connect_nodes(_link, target)
			select_node(target)
		_link = ""
	elif op == "move" and not tapped and _selected != "" and p.distance_to(_down) > 2:
		var delta := _move_delta(p)
		if not delta.is_zero_approx():
			if _selection.size() == 1:
				var pos := _position(_selected) + delta
				requested.emit({"op":"move", "id":_selected, "x":pos.x, "y":pos.y})
			else:
				var positions := []
				for id in _selection:
					var pos := _position(id) + delta
					positions.append([id, pos.x, pos.y])
				requested.emit({"op":"move_selection", "positions":positions})
	elif op == "ink":
		requested.emit({"op":"ink", "points":_points, "width":ink_width, "color":ink_color})
		_points = []
	_update_cursor()
	queue_redraw()


func _erase(p: Vector2) -> void:
	if navigation and navigation.erase_at(p):
		return
	for i in range(_strokes.size() - 1, -1, -1):
		if not _stroke_bounds[i].grow(9 / _zoom).has_point(p):
			continue
		var stroke: Dictionary = _strokes[i]
		var last := Vector2(stroke.points[0][0], stroke.points[0][1])
		for sample in stroke.points:
			var next := Vector2(sample[0], sample[1])
			var closest := last if last == next else Geometry2D.get_closest_point_to_segment(p, last, next)
			if closest.distance_to(p) <= 9 / _zoom + stroke.width * 0.5:
				requested.emit({"op":"erase", "index":i})
				return
			last = next


func _frame_rect(frame: Dictionary) -> Rect2:
	var bounds := _rect(frame.nodes[0])
	for id in frame.nodes:
		bounds = bounds.merge(_rect(id))
	if frame.collapsed:
		return Rect2(bounds.position, Vector2(CARD.x, 64))
	return bounds.grow_individual(18, 44, 18, 18)


func _visible_rect(id: String) -> Rect2:
	return _frame_rect(_membership[id]) if _folded.has(id) else _rect(id)


func _frame_at(world: Vector2) -> Dictionary:
	for i in range(_frames.size() - 1, -1, -1):
		var frame: Dictionary = _frames[i]
		var rect := _frame_rect(frame)
		if rect.has_point(world) and (frame.collapsed or world.y < rect.position.y + 36):
			return frame
	return {}


func _draw_frame(frame: Dictionary, area: Rect2) -> void:
	var rect := Rect2(_origin + area.position * _zoom, area.size * _zoom)
	if not rect.intersects(Rect2(Vector2.ZERO, size)):
		return
	var active: bool = frame.nodes.all(func(id): return _selection.has(id))
	var tint: Color = ACCENT.function[int(_dark)] if active else _secondary
	var box := StyleBoxFlat.new()
	box.set_corner_radius_all(maxi(2, roundi(12 * _zoom)))
	box.bg_color = _body_color if frame.collapsed else Color(tint, 0.055)
	box.border_color = Color(tint, 0.95 if active else 0.38)
	box.set_border_width_all(2 if active else 1)
	draw_style_box(box, rect)
	if _zoom < 0.25:
		return
	var center := rect.position + Vector2(18, 32 if frame.collapsed else 19) * _zoom
	var arrow := PackedVector2Array()
	for point in [Vector2(-5, -2), Vector2(0, 3), Vector2(5, -2)]:
		arrow.append(center + (point.rotated(-PI / 2) if frame.collapsed else point) * _zoom)
	draw_polyline(arrow, tint, maxf(1.5, 2 * _zoom), true)
	_label("Frame  ·  %d nodes" % frame.nodes.size(), center + Vector2(16 * _zoom, 0),
		rect.size.x - 44 * _zoom, maxi(9, roundi(14 * _zoom)), tint)


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), Color("#181818") if _dark else PAPER)
	_grid()
	var folded_rects := {}
	for frame in _frames:
		var area := _frame_rect(frame)
		if frame.collapsed:
			folded_rects[frame.nodes[0]] = area
		else:
			_draw_frame(frame, area)
	for edge in _edges:
		var source: String = _folded.get(edge.from, "")
		var target: String = _folded.get(edge.to, "")
		if source != "" and source == target:
			continue
		var a: Vector2
		var b: Vector2
		if source != "":
			var rect: Rect2 = folded_rects[source]
			a = Vector2(rect.end.x, rect.get_center().y)
		else:
			a = _jack(edge.from, true, edge.get("output", ""))
		if target != "":
			var rect: Rect2 = folded_rects[target]
			b = Vector2(rect.position.x, rect.get_center().y)
		else:
			b = _jack(edge.to, false, edge.get("input", ""))
		_wire(a, b, _accent(edge.from), _selection.has(edge.from) or _selection.has(edge.to))
	for id in folded_rects:
		_draw_frame(_membership[id], folded_rects[id])
	if _link != "":
		_wire(_jack(_link, true, _link_pin), _world(_pointer), _accent(_link), true)
	for id in _nodes:
		if id != _selected and not _folded.has(id):
			_card(id)
	if _selected != "" and not _folded.has(_selected):
		_card(_selected)
	draw_set_transform(_origin, 0, Vector2.ONE * _zoom)
	var visible_area := Rect2(_world(Vector2.ZERO), size / _zoom).grow(2 / _zoom)
	for i in _strokes.size():
		if visible_area.intersects(_stroke_bounds[i]):
			var stroke: Dictionary = _strokes[i]
			_ink(stroke.points, stroke.color, stroke.width)
	if not _points.is_empty():
		_ink(_points, ink_color, ink_width)
	if _gesture in ["capture", "box"]:
		draw_set_transform(Vector2.ZERO)
		var rect := Rect2(_down, _pointer - _down).abs()
		var tint: Color = ACCENT.function[int(_dark)]
		draw_rect(rect, Color(tint, 0.1))
		draw_rect(rect, tint, false, 1.5)


func _grid() -> void:
	var step := 26.0 * _zoom
	var stride := 1
	while step < 15:
		step *= 2
		stride *= 2
	if size.x * size.y / (step * step) > 24000:
		return
	var tint := Color("#b1b1b1") if _dark else Color("#575757")
	for i in range(ceili(-_origin.x / step), ceili((size.x - _origin.x) / step)):
		for j in range(ceili(-_origin.y / step), ceili((size.y - _origin.y) / step)):
			var p := _origin + Vector2(i, j) * step
			if i % (4 * stride) == 0 and j % (4 * stride) == 0:
				draw_circle(p, 1.0, Color(tint, 0.30), true, -1, true)
			elif i % (2 * stride) == 0 and j % (2 * stride) == 0:
				draw_circle(p, 0.8, Color(tint, 0.23), true, -1, true)
			else:
				draw_circle(p, 0.56, Color(tint, 0.17), true, -1, true)


func _accent(id: String) -> Color:
	return ACCENT[_nodes[id].kind][int(_dark)]


func _has_ports(node: Dictionary) -> bool:
	return not node.get("inputs", {}).is_empty() or not node.get("outputs", []).is_empty()


func _wire(start: Vector2, end: Vector2, color: Color, active: bool) -> void:
	var delta := end - start
	var reach := clampf(delta.x * 0.55, 44, 180) if delta.x >= 0 else clampf(
		-delta.x * 0.35 + 70 + absf(delta.y) * 0.08, 90, 240)
	var handle := Vector2(reach, 0)
	# A cubic stays inside the bounds of its endpoints and handles.
	var bounds := Rect2(start, delta).abs().expand(start + handle).expand(end - handle)
	if not Rect2(_world(Vector2.ZERO), size / _zoom).grow(12 / _zoom).intersects(bounds, true):
		return
	# At overview scale a short connection needs only a few segments.
	var extent := bounds.size.length() * _zoom
	var segments := 4 if extent < 20 else (12 if extent < 80 else 32)
	var points := PackedVector2Array()
	points.resize(segments + 1)
	for i in segments + 1:
		var p := start.bezier_interpolate(start + handle, end - handle, end, float(i) / segments)
		points[i] = _origin + p * _zoom
	var tint := Color(color, 1.0 if active else 0.72)
	draw_polyline(points, tint, 2.25 if active else 1.75, true)
	var length := 9.0 if active else 7.0
	if delta.length() * _zoom > 4.5 * length:
		var mid := segments >> 1
		var axis := points[mid - 1].direction_to(points[mid + 1]) * length
		var back := points[mid] - axis * 0.55
		var wing := axis.orthogonal() * 0.68
		draw_polyline([back + wing, points[mid] + axis * 0.55, back - wing], tint, length * 0.38, true)


func _label(text: String, at: Vector2, width: float, pixels: int, color: Color, right := false) -> void:
	if width < 2 or text.is_empty():
		return
	var line := TextLine.new()
	line.add_string(text, _font, pixels)
	line.width = width
	line.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	if right:
		line.alignment = HORIZONTAL_ALIGNMENT_RIGHT
	line.draw(get_canvas_item(), (at - Vector2(0, line.get_size().y * 0.5)).round(), color)


func _box(rect: Rect2, color: Color, radius: int) -> void:
	var box := StyleBoxFlat.new()
	box.set_corner_radius_all(radius)
	box.bg_color = color
	draw_style_box(box, rect)


func _card(id: String) -> void:
	var node: Dictionary = _nodes[id]
	var area := _rect(id)
	var rect := Rect2(_origin + area.position * _zoom, area.size * _zoom)
	if not Rect2(Vector2.ZERO, size).intersects(rect.grow(16)):
		return
	var accent := _accent(id)
	if _zoom < 0.14:
		draw_rect(rect, _body_color)
		draw_rect(rect, accent if _selection.has(id) else _divider, false, 1.0)
		return
	var box := StyleBoxFlat.new()
	box.set_corner_radius_all(maxi(6, roundi(12 * _zoom)))
	box.set_border_width_all(2 if _selection.has(id) else 1)
	box.border_color = Color("#515151") if _dark else Color("#c8c8c8")
	if _selection.has(id):
		box.border_color = accent
	elif _hover == id:
		box.border_color = Color("#898989") if _dark else Color("#808080")
	box.bg_color = _body_color
	box.shadow_color = Color(0, 0, 0, 0.18 if _dark else 0.045)
	box.shadow_size = 14
	box.shadow_offset = Vector2(0, 3)
	draw_style_box(box, rect)
	var w := rect.size.x
	var pos := rect.position
	var pad := maxf(7, 14 * _zoom)
	var title: String = node.title if node.title else "Untitled"
	if _zoom < 0.49:
		_label(title, pos + Vector2(pad, rect.size.y * 0.5), w - 2 * pad, 10, _text)
		return
	var icon_size := maxf(16, 21 * _zoom)
	var badge := Rect2(pos + Vector2(pad, maxf(4, 11 * _zoom)), Vector2.ONE * icon_size)
	_box(badge, BADGE[node.kind][int(_dark)], maxi(4, roundi(6 * _zoom)))
	draw_texture_rect(ICONS[node.kind], badge.grow(-icon_size * 0.14), false, accent)
	var title_x := badge.end.x + maxf(4, 7 * _zoom)
	_label(title, Vector2(title_x, badge.get_center().y), rect.end.x - title_x - pad,
		maxi(11, roundi(15 * _zoom)), _text)
	var custom: bool = _has_ports(node) or not node.get("code", "").is_empty()
	var pins_y := pos.y + (FUNCTION_BODY if custom else area.size.y) * _zoom
	var footer_y := pins_y - 27 * _zoom
	if _zoom >= 0.66:
		_preview(node.body, Rect2(pos.x + pad, badge.end.y + 5 * _zoom, w - 2 * pad,
			footer_y - badge.end.y - 9 * _zoom))
		draw_line(Vector2(pos.x + 1, footer_y), Vector2(rect.end.x - 1, footer_y), _divider)
		var kind: String = "LuaJIT" if custom else ("Plan" if node.kind == "function" else node.kind.capitalize())
		var status := _status(node, custom)
		var tint := _secondary
		if status == "Complete":
			tint = Color("#80dabb") if _dark else Color("#136245")
		elif status in ["Failed", "Blocked"]:
			tint = Color("#ff99a7") if _dark else Color("#a12132")
		var at := Vector2(pos.x + pad, (pins_y + footer_y) / 2)
		var px := maxi(9, roundi(12 * _zoom))
		_label(kind, at, w * 0.35, px, accent)
		_label(status, at + Vector2(w * 0.3, 0), w * 0.7 - 2 * pad, px, tint, true)
	if _has_ports(node):
		draw_line(Vector2(pos.x + 1, pins_y), Vector2(rect.end.x - 1, pins_y), _divider)
		draw_line(Vector2(rect.get_center().x, pins_y), Vector2(rect.get_center().x, rect.end.y - 1), _divider)
	for output in [false, true]:
		var names := _names(node, output)
		for pin in (names if names else [""]):
			var p := _origin + _jack(id, output, pin) * _zoom
			var r := maxf(5.4, 6.5 * _zoom)
			draw_circle(p, r, accent, true, -1, true)
			draw_circle(p, r - 1.6, _body_color, true, -1, true)
			if output:
				draw_circle(p, r * 0.38, accent, true, -1, true)
			if pin != "" and _zoom >= 0.6:
				_pin_label(node, p, pin, output)


func _preview(body: String, area: Rect2) -> void:
	var text := body.strip_edges().left(512).replace("\n", " ").replace("\t", " ")
	if text.is_empty():
		text = "No description yet"
	var px := maxi(9, roundi(13 * _zoom))
	var step := 16.5 * _zoom
	var paragraph := TextParagraph.new()
	paragraph.width = area.size.x
	paragraph.break_flags = TextServer.BREAK_WORD_BOUND | TextServer.BREAK_ADAPTIVE
	paragraph.add_string(text, _font, px)
	var lines := mini(paragraph.get_line_count(), mini(3, roundi(area.size.y / step)))
	var at := area.position + Vector2(0, 0.5 * (area.size.y - (lines - 1) * step))
	for i in lines:
		var span := paragraph.get_line_range(i)
		var content := text.substr(span.x, span.y - span.x).strip_edges()
		if i + 1 == lines and paragraph.get_line_count() > lines:
			content += "…"
		_label(content, at, area.size.x, px, _secondary)
		at.y += step


func _status(node: Dictionary, custom: bool) -> String:
	var links: Dictionary = _links[node.id]
	if custom:
		if _results.has(node.id):
			return _results[node.id]
		var missing := 0
		for key in node.inputs:
			if not links.pins.has(key) and node.inputs[key].strip_edges().is_empty():
				missing += 1
		return "%d missing" % missing if missing else "Ready"
	if links.incoming and links.outgoing:
		return "%d in  ·  %d out" % [links.incoming, links.outgoing]
	if links.incoming:
		return "1 prerequisite" if links.incoming == 1 else "%d prerequisites" % links.incoming
	if links.outgoing:
		return "Feeds 1 node" if links.outgoing == 1 else "Feeds %d nodes" % links.outgoing
	return "Unconnected"


func _pin_label(node: Dictionary, p: Vector2, key: String, output: bool) -> void:
	var tint := _text
	var value := "—"
	if not output:
		if _links[node.id].pins.has(key):
			value = "Linked"
			tint = ACCENT.function[int(_dark)]
		else:
			value = node.inputs[key].strip_edges().left(14).replace("\n", " ")
			if value.is_empty():
				value = "Empty"
				tint = Color("#f4c486") if _dark else Color("#784708")
	var px := maxi(8, roundi(12 * _zoom))
	var font := _font
	var pad := 4 * _zoom
	var max_width := 102 * _zoom
	var name_w := minf(font.get_string_size(key, HORIZONTAL_ALIGNMENT_LEFT, -1, px).x, max_width * 0.59)
	var chip_w := minf(font.get_string_size(value, HORIZONTAL_ALIGNMENT_LEFT, -1, px).x + 2 * pad,
		minf(51 * _zoom, max_width - name_w - pad))
	var name_at := p + Vector2(-14 * _zoom - name_w if output else 14 * _zoom, 0)
	var chip_at := name_at + Vector2(-chip_w - pad if output else name_w + pad, 0)
	var rect := Rect2(chip_at - Vector2(0, 9 * _zoom), Vector2(chip_w, 18 * _zoom))
	_box(rect, Color("#161616") if _dark else Color("#f4f4f4"), roundi(4 * _zoom))
	_label(key, name_at, name_w + 1, px, _secondary)
	_label(value, chip_at + Vector2(pad, 0), chip_w - 2 * pad + 1, px, tint)


func _ink(points: Array, rgb: int, width: float) -> void:
	var color := Color.hex((rgb << 8) | 0xff)
	var prev := Vector2(points[0][0], points[0][1])
	for p in points:
		var next := Vector2(p[0], p[1])
		var thickness: float = width * (0.25 + 0.75 * p[2])
		if prev != next:
			draw_line(prev, next, color, thickness, true)
		draw_circle(next, thickness * 0.5, color, true, -1, true)
		prev = next
