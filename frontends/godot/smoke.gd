## Run with scripts/godot.sh --headless --script res://smoke.gd
extends SceneTree

func _initialize() -> void:
	_run.call_deferred()

func _run() -> void:
	# A script error must not leave a hung test or a successful exit.
	create_timer(10.0).timeout.connect(func(): quit(1))
	var app = load("res://main.tscn").instantiate()
	root.add_child(app)
	await process_frame
	var canvas = app.canvas
	assert(canvas._nodes.size() == 4 and canvas._edges.size() == 4)
	app._edit({})
	app.heading.text = "Sound journal"
	app.body.text = "Birds at sunrise"
	app.editor.confirmed.emit()
	assert(canvas._nodes.size() == 5 and app.dirty)
	var note = canvas._nodes.values().back()
	assert(note.body == "Birds at sunrise")
	app._edit(note)
	app.body.text = "Early birds"
	app.editor.confirmed.emit()
	assert(canvas._nodes[note.id].body == "Early birds")
	app.tools.ink.pressed.emit()
	var start := Vector2(120, 180)
	canvas._begin(start, false, false)
	canvas._motion(start + Vector2(40, 0), 0.45)
	canvas._finish(start + Vector2(40, 0))
	assert(canvas._strokes.size() == 2)
	assert(is_equal_approx(canvas._strokes.back().points[1][2], 0.45))
	app.tools.erase.pressed.emit()
	canvas._begin(start, false, false)
	canvas._finish(start)
	assert(canvas._strokes.size() == 1)
	assert(app._apply({"op":"undo"}))
	assert(canvas._strokes.size() == 2)
	assert(app._apply({"op":"redo"}))
	assert(canvas._strokes.size() == 1)
	var file := FileAccess.create_temp(FileAccess.READ_WRITE, "looseleaf", "json", true)
	var target := file.get_path_absolute()
	file.close()
	var expected = app.graph.snapshot()
	var script: GDScript = canvas.get_script()
	var original := script.source_code
	var center: Vector2 = canvas.center_world()
	assert(app._reload_canvas(original.replace("17191c", "222233")))
	assert(canvas.PAPER == Color("#222233"))
	assert(canvas.center_world() == center and canvas._nodes.size() == 5)
	assert(app._reload_canvas(original))
	assert(app._apply({"op":"save", "path":target}))
	assert(not app.dirty)
	assert(app._apply({"op":"new"}))
	assert(canvas._nodes.is_empty())
	assert(app._apply({"op":"open", "path":target}))
	assert(app.graph.snapshot() == expected)
	DirAccess.remove_absolute(target)
	print("Looseleaf Godot round trip passed")
	quit()
