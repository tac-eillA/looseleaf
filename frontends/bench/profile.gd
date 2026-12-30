extends SceneTree

var graph := LooseleafGraph.new()
var canvas := preload("res://timed_canvas.gd").new()
var timings := {}

func _initialize() -> void:
	run.call_deferred()

func record(key: String, elapsed: int) -> void:
	if not timings.has(key):
		timings[key] = []
	timings[key].append(elapsed)

func redraw(key: String) -> void:
	canvas.draw_us = -1
	canvas.queue_redraw()
	await process_frame
	if canvas.draw_us < 0:
		await process_frame
	if canvas.draw_us < 0:
		push_error("Canvas draw callback missing")
		quit(1)
	record(key, canvas.draw_us)

func run() -> void:
	root.add_child(canvas)
	canvas.size = Vector2(1320, 860)
	var runs := int(OS.get_cmdline_user_args()[0])
	var path := ProjectSettings.globalize_path("res://synthetic.json")
	var start := Time.get_ticks_usec()
	var error := str(graph.command(JSON.stringify({"op":"open", "path":path})))
	var open_us := Time.get_ticks_usec() - start
	if error:
		push_error(error)
		quit(1)
		return
	var data: Dictionary = JSON.parse_string(graph.snapshot())
	var id: String = data.nodes[0].id
	var points := 0
	for stroke in data.strokes:
		points += stroke.points.size()
	var result := {"godot":Engine.get_version_info().string, "nodes":data.nodes.size(),
		"edges":data.edges.size(), "points":points, "open_us":open_us}
	for i in range(runs + 1):
		if i == 1:
			timings.clear()
		var request := JSON.stringify({"op":"move", "id":id, "x":1 + i % 2, "y":0})
		start = Time.get_ticks_usec()
		error = str(graph.command(request))
		var moved := Time.get_ticks_usec()
		var snapshot := graph.snapshot()
		var serialized := Time.get_ticks_usec()
		data = JSON.parse_string(snapshot)
		var parsed := Time.get_ticks_usec()
		canvas.set_graph(data)
		var applied := Time.get_ticks_usec()
		if error or canvas._nodes[id].x != 1 + i % 2:
			push_error("Move failed: " + error)
			quit(1)
			return
		record("move", moved - start)
		record("snapshot", serialized - moved)
		record("parse", parsed - serialized)
		record("set_graph", applied - parsed)
		record("edit_total", applied - start)
		canvas._zoom = 1.0
		canvas._origin = Vector2.ZERO
		await redraw("draw_1x")
		start = Time.get_ticks_usec()
		canvas._hit(Vector2(-500, -500))
		var hit := Time.get_ticks_usec()
		canvas._erase(Vector2(-500, -500))
		var erased := Time.get_ticks_usec()
		canvas.fit()
		record("fit", Time.get_ticks_usec() - erased)
		record("hit_miss", hit - start)
		record("erase_miss", erased - hit)
		await redraw("draw_fit")
	var summary := {}
	for key in timings:
		var values: Array = timings[key]
		values.sort()
		summary[key] = [values[(runs - 1) >> 1], values[ceili(0.95 * runs) - 1]]
	result["median_p95_us"] = summary
	print("BENCH ", JSON.stringify(result))
	quit()
