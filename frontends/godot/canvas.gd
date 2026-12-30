extends Control

## Only gesture previews live here. The host commits edits and returns a fresh snapshot.
signal requested(command: Dictionary)
signal edit_requested(node: Dictionary)
signal wire_requested(source: Dictionary, target: Dictionary)
signal context_requested(node: Dictionary, at: Vector2)
signal zoom_changed(value: float)

const CARD := Vector2(260, 160)
const ACCENTS := [Color("#9be4c3"), Color("#ffcb92"), Color("#98caf9"), Color("#c5afff")]
const PAPER := Color("#17191c")

var ink_color: int = 0x9be4c3
var ink_width: float = 4.0
var _nodes := {}
var _edges := []
var _strokes := []
var _tool := "select"
var _selected := ""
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
var _title_font := FontVariation.new()


func _ready() -> void:
	_title_font.base_font = get_theme_default_font()
	_title_font.variation_embolden = 0.6
	mouse_filter = Control.MOUSE_FILTER_STOP
	get_window().focus_exited.connect(_cancel)
	_hold.one_shot = true
	_hold.wait_time = 0.55
	add_child(_hold)
	_hold.timeout.connect(func(): _context(_down))


func set_graph(data: Dictionary) -> void:
	_nodes.clear()
	for node in data.nodes:
		_nodes[node.id] = node
	_edges = data.edges
	_strokes = data.strokes
	if not _nodes.has(_selected):
		_selected = ""
	if not _nodes.has(_link):
		_link = ""
	queue_redraw()


func select_node(id: String) -> void:
	_selected = id if _nodes.has(id) else ""
	queue_redraw()


func selected_id() -> String:
	return _selected


func focus_node(id: String) -> void:
	if not _nodes.has(id):
		return
	_cancel()
	select_node(id)
	_zoom = clampf(_zoom, 1.0, 1.5)
	_origin = size * 0.5 - Vector2(0, 13) - (_position(id) + CARD * 0.5) * _zoom
	zoom_changed.emit(_zoom)


func _context(p: Vector2) -> void:
	_cancel()
	var id := _hit(_world(p))
	if id != "":
		select_node(id)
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
	return _world(size * 0.5 - Vector2(0, 13))


func fit() -> void:
	var bounds := Rect2()
	var empty := true
	for node in _nodes.values():
		var rect := Rect2(Vector2(node.x, node.y), CARD)
		bounds = rect if empty else bounds.merge(rect)
		empty = false
	for stroke in _strokes:
		for p in stroke.points:
			var point := Vector2(p[0], p[1])
			bounds = Rect2(point, Vector2.ZERO) if empty else bounds.expand(point)
			empty = false
	var room := (size - Vector2(96, 236)).max(Vector2.ONE)
	_zoom = clampf(minf(room.x / maxf(bounds.size.x, 1), room.y / maxf(bounds.size.y, 1)), 0.001, 1.25)
	if empty:
		_zoom = 1.0
	_origin = size * 0.5 - Vector2(0, 13) - bounds.get_center() * _zoom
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
	return pos + _drag_delta if id == _selected else pos


func _hit(p: Vector2) -> String:
	if not _selected.is_empty() and Rect2(_position(_selected), CARD).has_point(p):
		return _selected
	var ids := _nodes.keys()
	ids.reverse()
	for id in ids:
		if Rect2(_position(id), CARD).has_point(p):
			return id
	return ""


func _unhandled_key_input(event: InputEvent) -> void:
	if not event.is_pressed() or event.is_echo() or event.is_command_or_control_pressed():
		return
	if event.keycode == KEY_ESCAPE:
		_cancel()
		select_node("")
	elif event.keycode in [KEY_ENTER, KEY_KP_ENTER] and _selected != "":
		edit_requested.emit(_nodes[_selected])
	elif event.keycode in [KEY_DELETE, KEY_BACKSPACE] and _selected != "":
		requested.emit({"op":"delete", "id":_selected})
	else:
		return
	get_viewport().set_input_as_handled()


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouse and event.device == InputEvent.DEVICE_ID_EMULATION:
		return
	if event is InputEventMouseButton:
		if event.button_index in [MOUSE_BUTTON_WHEEL_UP, MOUSE_BUTTON_WHEEL_DOWN]:
			if event.pressed:
				zoom_by(1.12 if event.button_index == MOUSE_BUTTON_WHEEL_UP else 1.0 / 1.12, event.position)
		elif event.button_index == MOUSE_BUTTON_LEFT or event.button_index == MOUSE_BUTTON_MIDDLE:
			if event.pressed:
				_begin(event.position, event.double_click, event.button_index == MOUSE_BUTTON_MIDDLE)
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


func _begin(p: Vector2, twice: bool, middle: bool) -> void:
	_down = p
	_pointer = p
	var world := _world(p)
	if middle or Input.is_key_pressed(KEY_SPACE) or _tool == "pan":
		_gesture = "pan"
	elif _tool == "ink":
		_gesture = "ink"
		_points = [[world.x, world.y, 1.0]]
	elif _tool == "erase":
		_gesture = "erase"
		_erase(world)
	else:
		var id := _hit(world)
		select_node(id)
		if _tool == "connect":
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
			_drag_delta = (p - _down) / _zoom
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
		_:
			if _link == "":
				return
	_pointer = p
	queue_redraw()


func _finish(p: Vector2) -> void:
	var tapped := not _hold.is_stopped()
	_hold.stop()
	var op := _gesture
	_gesture = ""
	_drag_delta = Vector2.ZERO
	if op == "link" and _link != "" and p.distance_to(_down) > 8:
		var target := _hit(_world(p))
		if target != "" and target != _link:
			_connect_nodes(_link, target)
			_link = ""
			select_node(target)
	elif op == "move" and not tapped and _selected != "" and p.distance_to(_down) > 2:
		var pos := _position(_selected) + (p - _down) / _zoom
		requested.emit({"op":"move", "id":_selected, "x":pos.x, "y":pos.y})
	elif op == "ink":
		requested.emit({"op":"ink", "points":_points, "width":ink_width, "color":ink_color})
		_points = []
	_update_cursor()
	queue_redraw()


func _erase(p: Vector2) -> void:
	for i in range(_strokes.size() - 1, -1, -1):
		var stroke: Dictionary = _strokes[i]
		var last := Vector2(stroke.points[0][0], stroke.points[0][1])
		for sample in stroke.points:
			var next := Vector2(sample[0], sample[1])
			var closest := last if last == next else Geometry2D.get_closest_point_to_segment(p, last, next)
			if closest.distance_to(p) <= 9 / _zoom + stroke.width * 0.5:
				requested.emit({"op":"erase", "index":i})
				return
			last = next


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), PAPER)
	var step := 24.0 * _zoom
	while step < 16.0:
		step *= 2
	var x := fposmod(_origin.x, step)
	while x < size.x:
		var y := fposmod(_origin.y, step)
		while y < size.y:
			draw_circle(Vector2(x, y), 1, Color("#34373d"))
			y += step
		x += step
	draw_set_transform(_origin, 0, Vector2.ONE * _zoom)
	var accents := {}
	var index := 0
	for id in _nodes:
		accents[id] = ACCENTS[index % ACCENTS.size()]
		index += 1
	for edge in _edges:
		if _nodes.has(edge.from) and _nodes.has(edge.to):
			_wire(edge.from, _position(edge.to) + CARD * 0.5, accents[edge.from], edge)
	if _link != "":
		_wire(_link, _world(_pointer), accents[_link], {})
	for id in _nodes:
		if id != _selected:
			_card(id, accents[id])
	if _selected != "":
		_card(_selected, accents[_selected])
	for stroke in _strokes:
		_ink(stroke.points, stroke.color, stroke.width)
	if not _points.is_empty():
		_ink(_points, ink_color, ink_width)


func _has_ports(node: Dictionary) -> bool:
	return not node.get("inputs", {}).is_empty() or not node.get("outputs", []).is_empty()


# One layout for both the card labels and the cable endpoints. Looseleaf allows
# six ports on each side. The description yields space as rows are added.
func _port_y(node: Dictionary, index: int) -> float:
	var count := maxi(node.inputs.size(), node.outputs.size())
	var spacing := minf(22, 74.0 / maxi(1, count - 1))
	return 143.0 - (count - 1 - index) * spacing


func _wire(id: String, end: Vector2, color: Color, edge: Dictionary) -> void:
	var start := _position(id) + CARD * 0.5
	var delta := end - start
	var axis := Vector2.RIGHT if absf(delta.x) >= CARD.x else Vector2.DOWN
	axis *= signf(delta.dot(axis))
	var named: bool = edge.get("input") or edge.get("output")
	if named:
		axis = Vector2.RIGHT
		var source: Dictionary = _nodes[id]
		var target: Dictionary = _nodes[edge.to]
		if edge.get("output"):
			start.y = _position(id).y + _port_y(source, source.outputs.find(edge.output))
		if edge.get("input"):
			end.y = _position(edge.to).y + _port_y(target, target.inputs.keys().find(edge.input))
	var radius := absf(CARD.dot(axis)) * 0.5
	start += axis * radius
	if not edge.is_empty():
		end -= axis * (radius + (5 if named else 1))
	var points := PackedVector2Array()
	if named and end.x < start.x:
		# Backward wires leave the right edge and reenter from the left.
		var top := _position(id).y
		var other := _position(edge.to).y
		var route := minf(top, other) - 24
		if absf(top - other) > CARD.y + 24:
			route = (top + other + CARD.y) * 0.5
		var a := Vector2(start.x, route)
		var b := Vector2(end.x, route)
		var bend := Vector2(48, 0)
		for i in 17:
			points.append(start.bezier_interpolate(start + bend, a + bend, a, i / 16.0))
		for i in 17:
			points.append(b.bezier_interpolate(b - bend, end - bend, end, i / 16.0))
	else:
		var handle := axis * maxf(12, (end - start).dot(axis) * 0.55)
		for i in 33:
			points.append(start.bezier_interpolate(start + handle, end - handle, end, i / 32.0))
	var active: bool = id == _selected or edge.get("to") == _selected
	var line := Color(color, 0.95 if active else 0.68)
	draw_polyline(points, line, maxf(1.4 / _zoom, 2.8 if active else 2.0), true)
	if not edge.is_empty() and _zoom >= 0.16:
		var length := maxf(5 / _zoom, 9)
		var arrow := end - axis * length
		var normal := axis.orthogonal() * length * 0.5
		draw_colored_polygon([end, arrow - normal, arrow + normal], color)


func _label(text: String, origin: Vector2, width: float, pixels: int, color: Color,
		bold := false, right := false) -> void:
	var line := TextLine.new()
	line.add_string(text, _title_font if bold else get_theme_default_font(), pixels)
	line.width = width
	line.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	if right:
		line.alignment = HORIZONTAL_ALIGNMENT_RIGHT
	line.draw(get_canvas_item(), origin.round(), color)


func _ports(node: Dictionary, corner: Vector2, accent: Color) -> void:
	for output in [false, true]:
		var names: Array = node.outputs if output else node.inputs.keys()
		for i in names.size():
			var p := corner + Vector2(CARD.x if output else 0, _port_y(node, i)) * _zoom
			var radius := maxf(3, 4 * _zoom)
			draw_circle(p, radius + _zoom, PAPER, true, -1, true)
			draw_circle(p, radius, accent, true, -1, true)
			if not output:
				draw_circle(p, radius * 0.53, PAPER, true, -1, true)
			_label(names[i], p + Vector2(-124 if output else 14, -8) * _zoom,
				110 * _zoom, roundi(12 * _zoom), accent, false, output)


func _card(id: String, accent: Color) -> void:
	var rect := Rect2(_position(id), CARD)
	if not Rect2(_world(Vector2.ZERO), size / _zoom).intersects(rect.grow(12)):
		return
	var node: Dictionary = _nodes[id]
	var selected := _selected == id
	var box := StyleBoxFlat.new()
	box.set_corner_radius_all(13)
	box.set_border_width_all(2 if selected else 1)
	box.border_color = accent if selected else Color("#42464d").lerp(accent, 0.15)
	box.bg_color = Color("#23252a").lerp(accent, 0.055)
	box.shadow_color = Color(0, 0, 0, 0.22)
	box.shadow_size = 8
	box.shadow_offset = Vector2(0, 4)
	draw_style_box(box, rect)
	if _zoom < 0.14:
		return
	if _zoom < 0.58:
		draw_set_transform(Vector2.ZERO)
		var center := _origin + (rect.position + CARD * 0.5) * _zoom
		var pixels := maxi(10, roundi(24 * _zoom))
		_label(node.title, center - Vector2(112 * _zoom, pixels * 0.65),
			224 * _zoom, pixels, accent, true)
		draw_set_transform(_origin, 0, Vector2.ONE * _zoom)
		return
	var font := get_theme_default_font()
	var pos := rect.position + Vector2(19, 18)
	# A tiny folded page distinguishes the note from the routing and function marks.
	var mark := pos + Vector2(0, 1)
	match node.kind:
		"system":
			for i in 5:
				var h: float = [5, 10, 14, 8, 4][i]
				var center := mark + Vector2(i * 3, 7)
				draw_line(center - Vector2(0, h / 2), center + Vector2(0, h / 2), accent, 1.7, true)
		"function":
			for i in 3:
				var top := mark + Vector2(i * 5, 0)
				draw_line(top, top + Vector2(0, 14), accent, 1.2, true)
				draw_circle(top + Vector2(0, [4, 10, 6][i]), 2, accent, true, -1, true)
		_:
			var icon := PackedVector2Array()
			for v in [Vector2(0,0), Vector2(11,0), Vector2(11,9), Vector2(7,13), Vector2(0,13), Vector2(0,0)]:
				icon.append(mark + v)
			draw_polyline(icon, accent, 1.3, true)
			draw_polyline([mark + Vector2(7,13), mark + Vector2(7,9), mark + Vector2(11,9)], accent, 1.3, true)
	# Draw text in screen pixels to keep glyphs sharp at fractional zoom.
	draw_set_transform(Vector2.ZERO)
	var text_pos := (_origin + pos * _zoom).round()
	var width := 222 * _zoom
	var custom: bool = _has_ports(node) or node.get("code")
	var kind: String = "LUA FUNCTION" if custom else node.kind.to_upper()
	if node.get("images", []).size():
		_label("IMG  %d" % node.images.size(), text_pos + Vector2(170, -2) * _zoom,
			52 * _zoom, roundi(12 * _zoom), accent, false, true)
	draw_string(font, text_pos + Vector2(22, 12) * _zoom, kind,
		HORIZONTAL_ALIGNMENT_LEFT, 200 * _zoom, roundi(11 * _zoom), accent)
	_label(node.title, text_pos + Vector2(0, 21 if custom else 25) * _zoom,
		width, roundi(18 * _zoom), Color("#f3f4f6"), true)
	var lines := 4
	if _has_ports(node):
		_ports(node, _origin + rect.position * _zoom, accent)
		lines = maxi(0, 4 - maxi(node.inputs.size(), node.outputs.size()))
	if lines > 0:
		draw_multiline_string(font, text_pos + Vector2(0, 68 * _zoom), node.body.left(512),
			HORIZONTAL_ALIGNMENT_LEFT, width, roundi(14 * _zoom), lines, Color("#c7cbd2"),
			TextServer.BREAK_WORD_BOUND | TextServer.BREAK_MANDATORY | TextServer.BREAK_ADAPTIVE)
	draw_set_transform(_origin, 0, Vector2.ONE * _zoom)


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
